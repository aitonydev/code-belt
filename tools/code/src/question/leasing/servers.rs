//! The language servers of one process: one table, which a call has for itself and the keeper has
//! for all its callers.
//!
//! A question holds a server only while it asks it. In the keeper the load of a server belongs to
//! the table and not to the question that came first: it takes from seconds to minutes, so that
//! question may leave while the load goes on for the next one.
//!
//! A server belongs to the folder that it was started in, its home, and ends with it. While no
//! question uses a rust-analyzer, a question of any worktree of the same family may borrow it.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use code_contract::ServerState;

use super::super::ending::Ending;
use super::lease::Lease;
use super::load::Load;
use super::table::{Awaited, State, Step, Table, Want};
use crate::provider::Provider;
use crate::session::{Budget, PendingSession, REQUEST_BOUND, SETTLEMENT, SessionEnd, Settlement};

/// How often a wait looks whether its caller has gone.
const POLL: Duration = Duration::from_millis(20);

/// The language servers of one process.
pub(crate) struct Servers {
    table: Mutex<Table>,
    changed: Condvar,
    /// Several callers use them, so a load outlives the question that started it.
    shared: bool,
}

impl Servers {
    /// The servers of one call, which end with it.
    pub(crate) fn of_a_call() -> Arc<Self> {
        Self::new(usize::MAX, false)
    }

    /// The servers that the keeper lends to every caller, at most `cap` at once.
    pub(crate) fn of_the_keeper(cap: usize) -> Arc<Self> {
        Self::new(cap, true)
    }

    fn new(cap: usize, shared: bool) -> Arc<Self> {
        Arc::new(Self { table: Mutex::new(Table::new(cap)), changed: Condvar::new(), shared })
    }

    pub(crate) const fn are_shared(&self) -> bool {
        self.shared
    }

    /// The name of one more question, by which the table knows what it holds.
    pub(crate) fn question(&self) -> u64 {
        self.lock().name()
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'t>(&'t self, table: MutexGuard<'t, Table>) -> MutexGuard<'t, Table> {
        self.changed
            .wait_timeout(table, POLL)
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }

    /// Changes one row, and wakes whoever waits for the table.
    fn update<T>(&self, change: impl FnOnce(&mut Table) -> T) -> T {
        let changed = change(&mut self.lock());
        self.changed.notify_all();
        changed
    }

    /// Lends the server that `want` describes, and starts it when there is none. A question waits
    /// while the server loads, while another question holds it, and for a place under the cap.
    pub(super) fn lend(self: &Arc<Self>, want: &Want<'_>, stop: &dyn Fn() -> bool) -> Result<Lease, Ending> {
        let place = Budget::after(REQUEST_BOUND);
        let mut awaited = Awaited::Question;
        loop {
            // The caller's own code never runs under the lock.
            if let Some(ending) = awaited.ending(place, stop) {
                return Err(ending);
            }
            match self.attempt(want, stop)? {
                ControlFlow::Break(lease) => return Ok(lease),
                ControlFlow::Continue(next) => awaited = next,
            }
        }
    }

    /// Takes one step towards a server, and says what is awaited when it is not there yet.
    fn attempt(self: &Arc<Self>, want: &Want<'_>, stop: &dyn Fn() -> bool) -> Result<ControlFlow<Lease, Awaited>, Ending> {
        let mut table = self.lock();
        Ok(match table.step(want)? {
            Step::Lent(id, provider) => ControlFlow::Break(Lease::of(self, id, provider, false)),
            Step::Load(id, load) => {
                drop(table);
                self.load(id, &load, want, stop)?.map_or(
                    ControlFlow::Continue(Awaited::Load(load)),
                    ControlFlow::Break,
                )
            }
            Step::Evict(id, provider) => {
                drop(table);
                self.end_row(id, provider, SETTLEMENT);
                ControlFlow::Continue(Awaited::Question)
            }
            Step::Wait(awaited) => {
                drop(self.wait(table));
                ControlFlow::Continue(awaited)
            }
        })
    }

    /// Ends a load. The questions that wait for it get the server, or learn why there is none.
    pub(super) fn loaded(&self, id: u64, load: &Load, result: Result<Provider, Ending>) {
        match result {
            Ok(provider) => self.take_back(id, provider, true),
            Err(failure) => {
                load.fail(failure);
                self.update(|table| table.remove(id));
            }
        }
    }

    /// Takes a server back from its question. One that is not fit for another ends here.
    pub(super) fn take_back(&self, id: u64, mut provider: Provider, fit: bool) {
        let fit = fit && provider.not_ready().is_none() && provider.forget().is_ok();
        let left = if fit {
            self.update(|table| table.keep(id, provider))
        } else {
            Some(provider)
        };
        if let Some(provider) = left {
            self.end_row(id, provider, SETTLEMENT);
        }
    }

    /// Frees the place of a server that its question lost.
    pub(super) fn lost(&self, id: u64) {
        self.update(|table| table.remove(id));
    }

    /// Ends the server of a row outside the lock, and drops the row once its process is gone.
    fn end_row(&self, id: u64, provider: Provider, settle: Duration) {
        let ended = provider.end(Budget::after(settle));
        self.update(|table| match ended {
            SessionEnd::Settled => table.remove(id),
            SessionEnd::Pending(owner) => table.set(id, State::Pending(owner)),
        });
    }

    /// Keeps a process whose end was not observed, so that no other starts beside it.
    pub(crate) fn unsettled(&self, home: &Path, owner: PendingSession) {
        self.update(|table| table.add(home, "", State::Pending(owner)));
    }

    /// Waits until each process that an earlier start left in `home` is gone, within `budget`, and
    /// says whether there was one.
    pub(super) fn settle_pending(
        &self,
        home: &Path,
        program: &str,
        budget: Budget,
        stop: &dyn Fn() -> bool,
    ) -> Result<bool, Ending> {
        let mut settled = false;
        while let Some((id, mut owner)) = self.next_pending(Some(home)) {
            if !matches!(owner.observe_until(budget.deadline(), stop), Ok(Some(_))) {
                let reason = owner.reason();
                self.update(|table| table.set(id, State::Pending(owner)));
                return Err(unverified(program, &reason, stop));
            }
            self.lost(id);
            settled = true;
        }
        Ok(settled)
    }

    /// One process that was left. The table is free again when this returns.
    fn next_pending(&self, home: Option<&Path>) -> Option<(u64, PendingSession)> {
        self.lock().take_pending(home)
    }

    /// Says that the server of `home` changed family, so that the next question looks again.
    pub(super) fn moved(&self, home: &Path, family: blake3::Hash) {
        self.update(|table| table.moved(home, family));
    }

    /// Ends the servers of `home`, or all of them, and says how those of each folder settled. A
    /// server in use ends when its question gives it back, which is waited for within `settle`.
    pub(crate) fn stop(&self, home: Option<&Path>, settle: Budget) -> Vec<(PathBuf, Settlement)> {
        let homes = self.lock().close(home);
        loop {
            self.end_closing(settle);
            if settle.left().is_zero() || !self.lock().is_closing(home) {
                break;
            }
            drop(self.wait(self.lock()));
        }
        let mut table = self.lock();
        homes
            .into_iter()
            .map(|home| {
                let left = table.reopen(&home);
                (home, Settlement::all(left))
            })
            .collect()
    }

    fn end_closing(&self, settle: Budget) {
        loop {
            let next = self.lock().take_idle(|row| row.closing);
            let Some((id, provider)) = next else { break };
            self.end_row(id, provider, settle.left());
        }
        self.observe(settle);
    }

    /// Looks once whether each process that was left has gone.
    fn observe(&self, until: Budget) {
        let mut left = Vec::new();
        while let Some((id, mut owner)) = self.next_pending(None) {
            match owner.observe_until(until.deadline(), &|| false) {
                Ok(Some(_)) => self.update(|table| table.remove(id)),
                _ => left.push((id, owner)),
            }
        }
        self.update(|table| {
            for (id, owner) in left {
                table.set(id, State::Pending(owner));
            }
        });
    }

    /// Ends each server that no question used for `idle`, and those whose folder is gone, as a
    /// deleted worktree is. True when the table is empty.
    pub(crate) fn reap(&self, idle: Duration) -> bool {
        let now = Budget::now();
        loop {
            let next = self
                .lock()
                .take_idle(|row| now.duration_since(row.used) >= idle || !row.home.exists());
            let Some((id, provider)) = next else { break };
            self.end_row(id, provider, SETTLEMENT);
        }
        // The keeper asks on its accept loop, so this look at an ended process does not wait.
        self.observe(Budget::until(now));
        let mut table = self.lock();
        table.abandon_lost_loads();
        table.is_empty()
    }

    /// Ends the server that was used longest ago, among those that no question holds. False when
    /// there is none.
    pub(crate) fn end_least_used(&self) -> bool {
        let next = self.lock().least_used();
        next.is_some_and(|(id, provider)| {
            self.end_row(id, provider, SETTLEMENT);
            true
        })
    }

    /// Each folder that has a server, with its state, in the order of the folders.
    pub(crate) fn status(&self) -> Vec<(PathBuf, ServerState)> {
        self.lock().status()
    }

    /// The program of each server that is there, with its folder.
    #[cfg(test)]
    pub(crate) fn programs(&self) -> Vec<(PathBuf, &'static str)> {
        self.lock().programs()
    }

    /// Why each process that was left is still kept.
    #[cfg(test)]
    pub(crate) fn pending(&self) -> Vec<String> {
        self.lock().pending()
    }

    /// How many servers were started so far.
    #[cfg(test)]
    pub(crate) fn starts(&self) -> usize {
        self.lock().starts
    }

    #[cfg(test)]
    pub(crate) fn serves(&self, home: &Path) -> bool {
        self.programs().iter().any(|(folder, _)| folder == home)
    }
}

impl Drop for Servers {
    fn drop(&mut self) {
        self.stop(None, Budget::after(SETTLEMENT));
    }
}

fn unverified(program: &str, reason: &str, stop: &dyn Fn() -> bool) -> Ending {
    if stop() {
        return Ending::Cancelled;
    }
    Ending::start_failed(format!(
        "{program} cannot start while earlier provider cleanup is unverified: {reason}"
    ))
}
