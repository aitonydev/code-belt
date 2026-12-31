//! The rows of the table of servers, and what a question finds there. Nothing here waits or ends a
//! process: the lock of the table is held for it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use code_contract::ServerState;

use super::super::ending::Ending;
use super::load::Load;
use crate::provider::rust_project::Project;
use crate::provider::{Profile, Provider};
use crate::session::{Budget, PendingSession, Settlement};

/// The server that a question asks for.
pub(super) struct Want<'w> {
    pub(super) root: &'w Path,
    pub(super) profile: &'static Profile,
    /// What the worktrees that can share the server have in common.
    pub(super) family: Option<blake3::Hash>,
    pub(super) project: Option<Arc<Project>>,
    /// The nested Cargo workspace that it must have loaded in place of the root's.
    pub(super) nested: Option<PathBuf>,
    pub(super) load_bound: Duration,
    pub(super) question: u64,
}

pub(super) enum State {
    Loading(Arc<Load>),
    Idle(Box<Provider>),
    /// The question that holds it.
    Lent(u64),
    /// Its end was not observed yet.
    Pending(PendingSession),
    /// Somebody ends it, or looks whether it has ended.
    Ending,
}

pub(super) struct Row {
    id: u64,
    pub(super) home: PathBuf,
    program: &'static str,
    family: Option<blake3::Hash>,
    nested: Option<PathBuf>,
    state: State,
    pub(super) used: Instant,
    /// A stop waits for it: it goes to no other question.
    pub(super) closing: bool,
}

impl Row {
    fn of(home: &Path, program: &'static str, state: State) -> Self {
        Self {
            id: 0,
            home: home.to_path_buf(),
            program,
            family: None,
            nested: None,
            state,
            used: Budget::now(),
            closing: false,
        }
    }

    const fn is_idle(&self) -> bool {
        matches!(self.state, State::Idle(_))
    }

    const fn is_lent_to(&self, question: u64) -> bool {
        matches!(self.state, State::Lent(holder) if holder == question)
    }

    /// Whether a question of `want` can ask this server.
    fn fits(&self, want: &Want<'_>) -> bool {
        let is_server = matches!(
            self.state,
            State::Loading(_) | State::Idle(_) | State::Lent(_)
        );
        is_server
            && !self.closing
            && (self.program, self.nested.as_ref()) == (want.profile.name, want.nested.as_ref())
            && self.is_of_the_repository(want)
    }

    fn is_of_the_repository(&self, want: &Want<'_>) -> bool {
        self.home == want.root || (self.family.is_some() && self.family == want.family)
    }

    fn state(&mut self) -> ServerState {
        match &mut self.state {
            State::Idle(provider) => ServerState::Idle { running: provider.running() },
            _ => ServerState::Active {},
        }
    }
}

/// What a question does next.
pub(super) enum Step {
    Lent(u64, Provider),
    /// The place is taken, and the question loads the server for it.
    Load(u64, Arc<Load>),
    /// Every place is taken, and this server was used longest ago.
    Evict(u64, Provider),
    Wait(Awaited),
}

/// What a question without a server waits for.
pub(super) enum Awaited {
    /// Another question, which holds the server.
    Question,
    Load(Arc<Load>),
    /// A place, and what the question is told when none came free in time.
    Place(Ending),
}

impl Awaited {
    /// Why the wait is over without a server.
    pub(super) fn ending(&self, place: Budget, stop: &dyn Fn() -> bool) -> Option<Ending> {
        if stop() {
            return Some(Ending::Cancelled);
        }
        match self {
            Self::Question => None,
            Self::Load(load) => load.failure(),
            Self::Place(full) => place.left().is_zero().then(|| full.clone()),
        }
    }
}

pub(super) struct Table {
    rows: Vec<Row>,
    cap: usize,
    next: u64,
    #[cfg(test)]
    pub(super) starts: usize,
}

impl Table {
    pub(super) const fn new(cap: usize) -> Self {
        Self {
            rows: Vec::new(),
            cap,
            next: 0,
            #[cfg(test)]
            starts: 0,
        }
    }

    pub(super) const fn name(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Lets a question into its workspace, unless a stop is ending the servers there. A worktree
    /// whose manifests changed leaves its family and takes its server along.
    fn enter(&mut self, want: &Want<'_>) -> Result<(), Ending> {
        if self.is_closing(Some(want.root)) {
            return Err(Ending::start_failed(
                "the servers of this workspace are being stopped".to_owned(),
            ));
        }
        for own in self.rows.iter_mut().filter(|row| row.home == want.root) {
            own.family = want.family.or(own.family);
        }
        Ok(())
    }

    /// What a question that wants a server does now.
    pub(super) fn step(&mut self, want: &Want<'_>) -> Result<Step, Ending> {
        self.enter(want)?;
        // Two questions that each hold a server and wait for the other's would never end.
        let holds = self.rows.iter().any(|row| row.is_lent_to(want.question));
        let found = self
            .rows
            .iter_mut()
            .filter(|row| row.fits(want))
            .max_by_key(|row| (row.is_idle(), row.home == want.root));
        match found {
            Some(row) if row.is_idle() => Ok(lend(row, want.question)),
            Some(Row { state: State::Loading(load), .. }) => Ok(Step::Wait(Awaited::Load(Arc::clone(load)))),
            Some(_) if !holds => Ok(Step::Wait(Awaited::Question)),
            _ => Ok(self.place(want)),
        }
    }

    /// A place for a new server, or the server that gives up its own.
    fn place(&mut self, want: &Want<'_>) -> Step {
        if self.rows.len() < self.cap {
            #[cfg(test)]
            {
                self.starts += 1;
            }
            let load = Arc::new(Load::default());
            let state = State::Loading(Arc::clone(&load));
            return Step::Load(self.add_wanted(want, state), load);
        }
        self.least_used().map_or_else(
            || {
                Step::Wait(Awaited::Place(Ending::start_failed(format!(
                    "each of the {} language servers that the keeper may hold is in use; ask again",
                    self.cap
                ))))
            },
            |(id, provider)| Step::Evict(id, provider),
        )
    }

    fn add_wanted(&mut self, want: &Want<'_>, state: State) -> u64 {
        let (program, nested) = (want.profile.name, want.nested.clone());
        self.push(Row { family: want.family, nested, ..Row::of(want.root, program, state) })
    }

    pub(super) fn add(&mut self, home: &Path, program: &'static str, state: State) -> u64 {
        self.push(Row::of(home, program, state))
    }

    fn push(&mut self, row: Row) -> u64 {
        let id = self.name();
        self.rows.push(Row { id, ..row });
        id
    }

    fn row(&mut self, id: u64) -> Option<&mut Row> {
        self.rows.iter_mut().find(|row| row.id == id)
    }

    /// Keeps a server that came back, or hands it out again when a stop waits for it.
    pub(super) fn keep(&mut self, id: u64, provider: Provider) -> Option<Provider> {
        if self.row(id).is_none_or(|row| row.closing) {
            return Some(provider);
        }
        self.set(id, State::Idle(Box::new(provider)));
        None
    }

    pub(super) fn set(&mut self, id: u64, state: State) {
        if let Some(row) = self.row(id) {
            row.state = state;
            row.used = Budget::now();
        }
    }

    pub(super) fn remove(&mut self, id: u64) {
        self.rows.retain(|row| row.id != id);
    }

    pub(super) const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Takes the first idle server that `chosen` accepts, to end it.
    pub(super) fn take_idle(&mut self, chosen: impl Fn(&Row) -> bool) -> Option<(u64, Provider)> {
        self.rows
            .iter_mut()
            .filter(|row| row.is_idle() && chosen(row))
            .find_map(take_provider)
    }

    pub(super) fn least_used(&mut self) -> Option<(u64, Provider)> {
        self.rows
            .iter_mut()
            .filter(|row| row.is_idle())
            .min_by_key(|row| row.used)
            .and_then(take_provider)
    }

    pub(super) fn take_pending(&mut self, home: Option<&Path>) -> Option<(u64, PendingSession)> {
        self.rows
            .iter_mut()
            .filter(|row| home.is_none_or(|home| row.home == home))
            .find_map(
                |row| match std::mem::replace(&mut row.state, State::Ending) {
                    State::Pending(owner) => Some((row.id, owner)),
                    state => {
                        row.state = state;
                        None
                    }
                },
            )
    }

    pub(super) fn moved(&mut self, home: &Path, family: blake3::Hash) {
        for row in self
            .rows
            .iter_mut()
            .filter(|row| row.home == home && row.family.is_some())
        {
            row.family = Some(family);
        }
    }

    /// Marks the servers of `home`, or all of them, for a stop, and names their folders.
    pub(super) fn close(&mut self, home: Option<&Path>) -> Vec<PathBuf> {
        let mut homes = Vec::new();
        for row in self
            .rows
            .iter_mut()
            .filter(|row| home.is_none_or(|home| row.home == home))
        {
            row.closing = true;
            homes.push(row.home.clone());
            if let State::Loading(load) = &row.state {
                load.abandon();
            }
        }
        homes.sort();
        homes.dedup();
        homes
    }

    pub(super) fn is_closing(&self, home: Option<&Path>) -> bool {
        self.rows
            .iter()
            .any(|row| row.closing && home.is_none_or(|home| row.home == home))
    }

    /// Why each server of `home` is still there after a stop. One that a question holds ends when it
    /// comes back; what is left of an ended one no longer keeps a question away.
    pub(super) fn reopen(&mut self, home: &Path) -> Vec<Settlement> {
        self.rows
            .iter_mut()
            .filter(|row| row.closing && row.home == home)
            .map(|row| {
                if let State::Pending(owner) = &row.state {
                    row.closing = false;
                    return Settlement::Unsettled(owner.reason());
                }
                Settlement::Unsettled("a question still used the session".to_owned())
            })
            .collect()
    }

    /// Stops the loads of folders that are gone.
    pub(super) fn abandon_lost_loads(&mut self) {
        for row in &self.rows {
            if let State::Loading(load) = &row.state
                && !row.home.exists()
            {
                load.abandon();
            }
        }
    }

    pub(super) fn status(&mut self) -> Vec<(PathBuf, ServerState)> {
        let mut homes: BTreeMap<PathBuf, ServerState> = BTreeMap::new();
        for row in &mut self.rows {
            let state = row.state();
            homes
                .entry(row.home.clone())
                .and_modify(|whole| *whole = together(whole.clone(), state.clone()))
                .or_insert(state);
        }
        homes.into_iter().collect()
    }

    #[cfg(test)]
    pub(super) fn programs(&self) -> Vec<(PathBuf, &'static str)> {
        self.rows
            .iter()
            .filter(|row| !matches!(row.state, State::Pending(_)))
            .map(|row| (row.home.clone(), row.program))
            .collect()
    }

    #[cfg(test)]
    pub(super) fn pending(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter_map(|row| match &row.state {
                State::Pending(owner) => Some(owner.reason()),
                _ => None,
            })
            .collect()
    }
}

/// The state of a folder with several servers: in use while one is, and running while one runs.
const fn together(one: ServerState, other: ServerState) -> ServerState {
    match (one, other) {
        (ServerState::Idle { running: one }, ServerState::Idle { running: other }) => {
            ServerState::Idle { running: one || other }
        }
        _ => ServerState::Active {},
    }
}

fn lend(row: &mut Row, question: u64) -> Step {
    row.used = Budget::now();
    match std::mem::replace(&mut row.state, State::Lent(question)) {
        State::Idle(provider) => Step::Lent(row.id, *provider),
        state => {
            row.state = state;
            Step::Wait(Awaited::Question)
        }
    }
}

fn take_provider(row: &mut Row) -> Option<(u64, Provider)> {
    match std::mem::replace(&mut row.state, State::Ending) {
        State::Idle(provider) => Some((row.id, *provider)),
        state => {
            row.state = state;
            None
        }
    }
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;
