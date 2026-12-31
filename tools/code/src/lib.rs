#![forbid(unsafe_code)]

//! Private implementation of Code Belt.
//!
//! One question takes one path. `workspace` reads the files once and keeps every occurrence of
//! the name. `syntax` finds the declarations of the target in its file. `session` starts the
//! language server, and `provider` records what it says about each occurrence. Then the files
//! are compared with what was read first, and `answer` gives every occurrence its verdict and
//! settles the outcome. The `question` module holds the steps of each question, one file for each.

mod cli;
pub use cli::run;
mod answer;
mod cache;
mod change;
mod clock;
mod conventions;
mod describe;
mod format_edges;
mod format_queries;
mod graph;
mod index;
mod pattern;
mod probe;
mod provider;
mod question;
mod runtime;
mod session;
mod setup;
mod shown;
mod syntax;
mod uses;
mod workspace;

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use ait_core::Missing;
use code_contract::Refusal;

#[cfg(test)]
use crate::provider::LOAD_BOUND;
#[cfg(test)]
use crate::question::show_text;
use crate::question::{Ending, Phases, answer_failed, declarations, settled, settled_answer};
pub use crate::session::SessionPolicy;

/// What this machine lacks for one operation of Code Belt, by its key (`describe`): each
/// language server that the operation needs and that is not installed, with the command that
/// installs it. An operation that needs nothing, or has everything, gets an empty list.
#[must_use]
fn missing_servers(operation: &str) -> Vec<Missing> {
    // The CLI process serves one describe request. Keep this lazy so ordinary
    // questions and the keeper never pay for discovery or use this snapshot.
    static MISSING: std::sync::LazyLock<std::collections::BTreeMap<&str, Vec<Missing>>> = std::sync::LazyLock::new(|| {
        describe::inventory(|program| match program {
            provider::json::LANGUAGE_SERVER => provider::look_for_json().is_ok(),
            provider::yaml::LANGUAGE_SERVER => provider::look_for_yaml().is_ok(),
            _ => session::installed(program),
        })
    });
    MISSING.get(operation).cloned().unwrap_or_default()
}

pub use crate::session::service::keep;
pub(crate) use crate::session::service::{session_status, session_stop};

/// The filesystem boundary for one question, and whose language servers answer it.
#[derive(Clone, Debug)]
pub struct Admission {
    pub workspace: PathBuf,
    pub sessions: SessionPolicy,
}

/// One Code Belt call scope. A server is started only when a question asks it, is kept for the next
/// question of the same scope, and ends when this value is dropped.
pub struct Code {
    workspace: PathBuf,
    sessions: SessionPolicy,
    rust_project: RefCell<Option<std::sync::Arc<provider::rust_project::Project>>>,
    servers: std::sync::Arc<question::Servers>,
    /// How the table of servers knows what this scope holds.
    question: u64,
    /// The folder that holds the index of each workspace; `None` when this machine has none.
    index_home: Option<PathBuf>,
}

impl std::fmt::Debug for Code {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Code Belt")
            .field("workspace", &self.workspace)
            .field("sessions", &self.sessions)
            .finish_non_exhaustive()
    }
}

impl Code {
    /// Which evidence sources this build can use for each language and format.
    #[must_use]
    fn evidence_matrix() -> code_contract::DescribeAnswer {
        describe::evidence_matrix()
    }

    /// Admits the workspace folder. It refuses a path that is no folder that can be read.
    pub fn open(admission: &Admission) -> Result<Self, Refusal> {
        let not_read = |reason: String| Refusal::WorkspaceNotRead { reason };
        let workspace = std::fs::canonicalize(&admission.workspace)
            .map_err(|error| not_read(format!("{}: {error}", admission.workspace.display())))?;
        if !workspace.is_dir() {
            return Err(not_read(format!(
                "{} is not a folder",
                admission.workspace.display()
            )));
        }
        let index_home = index::default_home(&workspace);
        let servers = question::Servers::of_a_call();
        Ok(Self {
            workspace,
            sessions: admission.sessions,
            rust_project: RefCell::new(None),
            question: servers.question(),
            servers,
            index_home,
        })
    }

    /// The same workspace, with its index kept in `home` instead of the data directory of this user.
    #[cfg(test)]
    fn with_index_home(mut self, home: PathBuf) -> Self {
        self.index_home = Some(home);
        self
    }

    /// The same workspace, asking the servers of the keeper.
    fn sharing(mut self, servers: std::sync::Arc<question::Servers>) -> Self {
        self.question = servers.question();
        self.servers = servers;
        self
    }

    /// The workspace folder as it was admitted: an absolute path with no symbolic link.
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }
}

#[cfg(test)]
#[path = "question/selection_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/internal/show_key.rs"]
mod show_key;

#[cfg(test)]
#[path = "../tests/process/internal/find.rs"]
mod process;

#[cfg(test)]
#[path = "../tests/process/internal/matching.rs"]
mod matching_process;

#[cfg(test)]
#[path = "../tests/acceptance/internal/phases.rs"]
mod acceptance;
