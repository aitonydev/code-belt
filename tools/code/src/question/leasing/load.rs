//! The start of a server. A call loads its own while it waits. The keeper loads on a thread, so that
//! the load goes on when the question that started it has left.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use super::super::ending::Ending;
use super::lease::Lease;
use super::servers::Servers;
use super::table::{State, Want};
use crate::describe;
use crate::provider::{Analysed, Provider};
use crate::session::{Budget, NotStarted, SessionStartFailure};

/// How one load stands, for the questions that wait for it.
#[derive(Default)]
pub(super) struct Load {
    abandoned: AtomicBool,
    failed: OnceLock<Ending>,
}

impl Load {
    /// Tells the load to stop: its folder ends.
    pub(super) fn abandon(&self) {
        self.abandoned.store(true, Ordering::SeqCst);
    }

    pub(super) fn fail(&self, ending: Ending) {
        // Nobody who waits asked for this end.
        let ending = match ending {
            Ending::Cancelled => Ending::start_failed("the server was stopped while it loaded".to_owned()),
            other => other,
        };
        let _ = self.failed.set(ending);
    }

    pub(super) fn failure(&self) -> Option<Ending> {
        self.failed.get().cloned()
    }
}

impl Servers {
    /// Loads the server of a place that a question took. `None`: it loads on a thread of its own.
    pub(super) fn load(
        self: &Arc<Self>,
        id: u64,
        load: &Arc<Load>,
        want: &Want<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<Lease>, Ending> {
        if self.are_shared() {
            return self.load_beside(id, load, want).map(|()| None);
        }
        match self.start(want, stop) {
            Ok(provider) => {
                self.lock().set(id, State::Lent(want.question));
                Ok(Some(Lease::of(self, id, provider, true)))
            }
            Err(ending) => {
                self.lost(id);
                Err(ending)
            }
        }
    }

    fn load_beside(self: &Arc<Self>, id: u64, load: &Arc<Load>, want: &Want<'_>) -> Result<(), Ending> {
        let (servers, load) = (Arc::clone(self), Arc::clone(load));
        let (root, project, nested) = (
            want.root.to_path_buf(),
            want.project.clone(),
            want.nested.clone(),
        );
        let Want { profile, family, load_bound, question, .. } = *want;
        thread::Builder::new()
            .name("code-keeper-load".to_owned())
            .spawn(move || {
                let want = Want { root: &root, profile, family, project, nested, load_bound, question };
                let started = servers.start(&want, &|| load.abandoned.load(Ordering::SeqCst));
                servers.loaded(id, &load, started);
            })
            .map(drop)
            .map_err(|error| {
                self.lost(id);
                Ending::start_failed(format!("no thread to load the server: {error}"))
            })
    }

    fn start(&self, want: &Want<'_>, stop: &dyn Fn() -> bool) -> Result<Provider, Ending> {
        let program = want.profile.name;
        let budget = self.admit(want.root, program, want.load_bound, stop)?;
        Provider::start_with_budget(
            want.root,
            want.profile,
            budget,
            want.load_bound,
            Analysed { project: want.project.as_deref(), nested: want.nested.as_deref() },
            stop,
        )
        .map_err(|failure| self.start_failed(want.root, program, failure, stop))
    }

    /// The time that `program` may take to start in `root`, once what an earlier start left there
    /// is gone.
    pub(crate) fn admit(&self, root: &Path, program: &str, bound: Duration, stop: &dyn Fn() -> bool) -> Result<Budget, Ending> {
        let budget = Budget::after(bound);
        let settled = self.settle_pending(root, program, budget, stop)?;
        Ending::check_stop(stop)?;
        if settled && budget.left().is_zero() {
            return Err(Ending::start_failed(format!(
                "{program} cleanup was verified, but no caller budget remained to start it"
            )));
        }
        Ok(budget)
    }

    /// Why `program` did not start in `root`. A process that it left there is kept until it is gone.
    pub(crate) fn start_failed(
        &self,
        root: &Path,
        program: &str,
        failure: SessionStartFailure,
        stop: &dyn Fn() -> bool,
    ) -> Ending {
        match failure {
            SessionStartFailure::BeforeStart(NotStarted::Missing) => Ending::Unavailable(describe::missing_program(program)),
            SessionStartFailure::BeforeStart(NotStarted::Failed(_)) if stop() => Ending::Cancelled,
            SessionStartFailure::BeforeStart(NotStarted::Failed(reason)) => {
                Ending::start_failed(format!("{program} did not start: {reason}"))
            }
            SessionStartFailure::Started { detail, owner } => {
                self.unsettled(root, owner);
                Ending::start_failed(format!(
                    "{program} started but cleanup remains unverified: {detail}"
                ))
            }
        }
    }
}
