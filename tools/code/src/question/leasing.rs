//! Leasing: which language server answers a question, and for how long the question holds it.

mod family;
mod lease;
mod load;
mod servers;
mod table;

use std::path::{Path, PathBuf};
use std::time::Duration;

use ait_core::Outcome;
use code_contract::{ChangePlan, Refusal};
use serde::de::DeserializeOwned;

use crate::provider::{LOAD_BOUND, Language, Profile, Provider};
use crate::session::{Budget, SessionStartFailure, service};
use crate::{Code, change};

use self::family::Tree;
pub(crate) use self::lease::Lease;
pub(crate) use self::servers::Servers;
use self::table::Want;
use super::ending::{Ending, Interrupted, leaves_it_fit};

/// What a server answered, with its description.
type Answered<T> = Result<(T, code_contract::Provider), Ending>;

impl Code {
    /// The server of `language` for this question, which waits at most `load_bound` for a load.
    pub(crate) fn lease(&self, language: Language, load_bound: Duration, stop: &dyn Fn() -> bool) -> Result<Lease, Ending> {
        self.lease_profile(language.profile(), load_bound, stop)
    }

    /// Asks a server that has loaded the Cargo workspace in `nested` one question.
    pub(super) fn ask_provider_of_nested<T>(
        &self,
        nested: &Path,
        load_bound: Duration,
        stop: &dyn Fn() -> bool,
        ask: impl FnOnce(&mut Provider) -> Result<T, Ending>,
    ) -> Result<T, Ending> {
        let profile = Language::Rust.profile();
        let lease = self.lease_loaded(profile, Some(nested.to_path_buf()), load_bound, stop)?;
        asked(lease, true, ask).map(|(answer, _)| answer)
    }

    /// The server of `profile` for this question, brought to the disk as it is now.
    pub(crate) fn lease_profile(
        &self,
        profile: &'static Profile,
        load_bound: Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<Lease, Ending> {
        self.lease_loaded(profile, None, load_bound, stop)
    }

    fn lease_loaded(
        &self,
        profile: &'static Profile,
        nested: Option<PathBuf>,
        load_bound: Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<Lease, Ending> {
        // Only the keeper serves worktrees that could share a server.
        let shares = self.servers.are_shared() && Language::Rust.profile().name == profile.name;
        let tree = shares.then(|| Tree::read(&self.workspace, stop)).flatten();
        let want = Want {
            root: &self.workspace,
            profile,
            family: tree.as_ref().map(|tree| tree.family),
            project: self.rust_project.borrow().clone(),
            nested,
            load_bound,
            question: self.question,
        };
        loop {
            let mut lease = self.servers.lend(&want, stop)?;
            if lease.fresh {
                return Ok(lease);
            }
            match self.brought_here(&mut lease, tree.as_ref(), stop) {
                Ok(()) => return Ok(lease),
                Err(still_fit) => lease.give_back(still_fit),
            }
        }
    }

    /// Shows a kept server what this question would read. Refused, it says whether the server is
    /// still fit for another question.
    fn brought_here(&self, provider: &mut Provider, tree: Option<&Tree>, stop: &dyn Fn() -> bool) -> Result<(), bool> {
        let current = provider.running() && provider.resolution_is_current(self.rust_project.borrow().as_deref());
        if !current {
            return Err(false);
        }
        // A question that was stopped here has asked the server nothing.
        let Some(tree) = tree else {
            return provider.follow_the_disk().map_err(|_| stop());
        };
        if provider.home() == self.workspace {
            return provider
                .look_at(&self.workspace, &tree.sources, &tree.sources, stop)
                .map_err(|_| stop());
        }
        // The home may have changed since its own last question.
        let home = Tree::read(provider.home(), stop).ok_or_else(stop)?;
        self.servers.moved(provider.home(), home.family);
        if home.family != tree.family {
            return Err(true);
        }
        provider
            .look_at(&self.workspace, &home.sources, &tree.sources, stop)
            .map_err(|_| stop())
    }

    /// The answer of the keeper, for a caller whose lifetime asks for it; see [`service`].
    pub(crate) fn kept<V, G>(
        &self,
        question: impl FnOnce() -> service::Question,
        stop: &dyn Fn() -> bool,
    ) -> Option<Outcome<V, G, Refusal>>
    where
        Outcome<V, G, Refusal>: DeserializeOwned,
    {
        service::outcome_of_the_keeper(self.sessions, &self.workspace, question, stop)
    }

    /// Asks the server of `language` one question, and returns its answer with the description of the
    /// server. A server that is not ready is refused.
    pub(crate) fn ask_provider<T, E>(
        &self,
        language: Language,
        stop: &dyn Fn() -> bool,
        ask: impl FnOnce(&mut Provider) -> Result<T, E>,
    ) -> Answered<T>
    where
        E: Interrupted + Into<Ending>,
    {
        ask_leased(self.lease(language, LOAD_BOUND, stop)?, true, ask)
    }

    /// Asks the server of `language` one question, also when it has not finished loading: `ask` says
    /// then what is missing from its answer.
    pub(super) fn ask_provider_within<T>(
        &self,
        language: Language,
        load_bound: Duration,
        stop: &dyn Fn() -> bool,
        ask: impl FnOnce(&mut Provider) -> Result<T, Ending>,
    ) -> Answered<T> {
        asked(self.lease(language, load_bound, stop)?, true, ask)
    }

    /// Writes a plan and checks it. The check needs the memory of the servers that this call kept.
    pub(crate) fn commit(&self, plan: &ChangePlan, stop: &dyn Fn() -> bool) -> Result<change::Settled, Ending> {
        self.end_own_servers();
        change::commit_with_receipts(&self.workspace, plan, stop)
    }

    /// Ends the idle servers of a call. Those of the keeper stay.
    pub(crate) fn end_own_servers(&self) {
        while !self.servers.are_shared() && self.servers.end_least_used() {}
    }

    pub(crate) fn admit_provider_start(
        &self,
        program: &str,
        bound: Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<Budget, Ending> {
        self.servers.admit(&self.workspace, program, bound, stop)
    }

    pub(crate) fn provider_start_failed(&self, program: &str, failure: SessionStartFailure, stop: &dyn Fn() -> bool) -> Ending {
        self.servers
            .start_failed(&self.workspace, program, failure, stop)
    }
}

/// Asks a leased server one question and ends its lease, and the server too unless `keep`. One that
/// is not ready is refused.
pub(super) fn ask_leased<T, E>(lease: Lease, keep: bool, ask: impl FnOnce(&mut Provider) -> Result<T, E>) -> Answered<T>
where
    E: Interrupted + Into<Ending>,
{
    if let Some(reason) = lease.not_ready() {
        let detail = reason.to_owned();
        lease.give_back(false);
        return Err(Ending::start_failed(detail));
    }
    asked(lease, keep, ask)
}

fn asked<T, E>(mut lease: Lease, keep: bool, ask: impl FnOnce(&mut Provider) -> Result<T, E>) -> Answered<T>
where
    E: Interrupted + Into<Ending>,
{
    let answer = ask(&mut lease);
    let info = lease.info();
    lease.give_back(keep && leaves_it_fit(&answer));
    Ok((answer.map_err(Into::into)?, info))
}

#[cfg(test)]
#[path = "../../tests/process/internal/leasing.rs"]
mod process;
