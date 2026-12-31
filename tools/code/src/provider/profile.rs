//! What differs between the language servers: the program, how it starts, the language of a
//! file, and when its answers are final. Everything else is one protocol client.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use code_contract::{LanguageName, Limit};

use crate::session::{NoAnswer, NotStarted, REQUEST_BOUND, Session};

use super::Population;

/// A language that Code Belt reads, chosen by the name of a file.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Language {
    TypeScript,
    Rust,
    Python,
    Go,
    Java,
    Ruby,
}

/// Providers qualified for finding a definition at a place.
pub(crate) const PLACE_PROVIDERS: &[Language] = &[Language::TypeScript, Language::Rust];

/// Every language that has a provider, in the order a search reads them.
pub(crate) const LANGUAGES: [Language; 6] = [
    Language::TypeScript,
    Language::Rust,
    Language::Python,
    Language::Go,
    Language::Java,
    Language::Ruby,
];

impl Language {
    /// The provider for a named language, if one has been qualified.
    pub(crate) fn for_name(language: LanguageName) -> Option<Self> {
        const PROVIDED: [(LanguageName, Language); 7] = [
            (LanguageName::TypeScript, Language::TypeScript),
            (LanguageName::JavaScript, Language::TypeScript),
            (LanguageName::Rust, Language::Rust),
            (LanguageName::Python, Language::Python),
            (LanguageName::Go, Language::Go),
            (LanguageName::Java, Language::Java),
            (LanguageName::Ruby, Language::Ruby),
        ];
        PROVIDED
            .into_iter()
            .find_map(|(named, provided)| (named == language).then_some(provided))
    }

    /// The language of a file with this name, when Code Belt has a provider for it.
    pub(crate) fn of(path: &Path) -> Option<Self> {
        crate::syntax::language::of(path).and_then(Self::for_name)
    }

    /// How the provider of this language is started and when it can be asked.
    pub(crate) fn profile(self) -> &'static Profile {
        const PROFILES: [(Language, &Profile); 6] = [
            (Language::TypeScript, &TSRS),
            (Language::Rust, &RUST_ANALYZER),
            (Language::Python, &BASEDPYRIGHT),
            (Language::Go, &GOPLS),
            (Language::Java, &JDTLS),
            (Language::Ruby, &RUBY_LSP),
        ];
        PROFILES
            .into_iter()
            .find_map(|(language, profile)| (language == self).then_some(profile))
            .unwrap_or_else(|| unreachable!("every language has a profile"))
    }
}

/// What differs between the language servers: the program, how it is started, the language of
/// an opened file, and when its answers are final. Everything else is one protocol client.
pub(crate) struct Profile {
    /// The name in answers, and the program on `PATH`.
    pub name: &'static str,
    pub arguments: &'static [&'static str],
    /// The language identifier of the protocol for a file.
    pub language_id: fn(&Path) -> &'static str,
    pub readiness: Readiness,
    /// Which of the symbols of a file `unused` judges.
    pub population: Population,
    /// The kinds of use that this language lets a program make without the server seeing them.
    pub limits: &'static [Limit],
    /// The longest the server may take to answer `initialize`. ruby-lsp composes its own bundle
    /// and runs `bundle update` against rubygems.org before it answers: 20.2 s on a fresh copy of
    /// thor, with every gem already installed. jdtls passes 20 s when the machine is busy.
    pub start_bound: Duration,
    /// The longest that one request waits for its answer. jdtls answers a rename of a method of a
    /// hierarchy by searching every unit of the build in that one request: 90 s for a method that
    /// 92 files of commons-geometry use, in a debug build. basedpyright analyses each file that a
    /// move of a folder edits before it answers: past 20 s on a busy machine for the 13 files of
    /// `allauth/account/views`. rust-analyzer infers each body that spells a name when it is first
    /// asked for its references: past 20 s in the 240 crates of Zed. The other servers answer from an
    /// index they have finished.
    pub request_bound: Duration,
    /// How many files a kept session leaves open between two questions. rust-analyzer holds the text of
    /// every file whether it is open or not, so a file is sent again only when it changed: 623 files and
    /// 14 MB for one method of Ruff. The other servers choose their projects by the files that are open,
    /// so for them a question starts with none.
    pub keeps_open: usize,
}

/// When the answers of a server are final.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Readiness {
    /// As soon as it has answered the first request: `tsrs` loads a project when a file of it
    /// is opened, before it answers about that file.
    AtOnce,
    /// Wait for quiescence: rust-analyzer can return partial answers while loading the workspace.
    Quiescent,
    /// Wait until every piece of work-done progress that the server began has ended: gopls and
    /// ruby-lsp report loading and indexing so, and answer from a partial index before.
    ProgressEnded,
    /// Wait for jdtls to report `ServiceReady` on `language/status`, after it imports the build,
    /// and then for the indexing that it reports as progress to end.
    ServiceReady,
}

pub(crate) const TSRS: Profile = Profile {
    name: "tsrs",
    arguments: &["--lsp", "--stdio"],
    language_id: |path| match path.extension().and_then(|extension| extension.to_str()) {
        Some("tsx" | "jsx") => "typescriptreact",
        Some("js" | "mjs" | "cjs") => "javascript",
        _ => "typescript",
    },
    readiness: Readiness::AtOnce,
    population: Population::TopLevel,
    limits: &[],
    start_bound: REQUEST_BOUND,
    request_bound: REQUEST_BOUND,
    keeps_open: 0,
};

pub(crate) const RUST_ANALYZER: Profile = Profile {
    name: "rust-analyzer",
    arguments: &[],
    language_id: |_| "rust",
    readiness: Readiness::Quiescent,
    population: Population::RustItems,
    limits: &[],
    start_bound: LOAD_BOUND,
    request_bound: LOAD_BOUND,
    keeps_open: 8192,
};

pub(crate) const SVELTE: Profile = Profile {
    name: super::svelte::LANGUAGE_SERVER,
    arguments: &["--stdio"],
    language_id: |_| "svelte",
    readiness: Readiness::AtOnce,
    population: Population::TopLevel,
    limits: &[],
    start_bound: REQUEST_BOUND,
    request_bound: REQUEST_BOUND,
    keeps_open: 0,
};

pub(crate) const ANGULAR: Profile = Profile {
    name: super::angular::LANGUAGE_SERVER,
    arguments: &[],
    language_id: |path| match path.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "html",
        _ => "typescript",
    },
    readiness: Readiness::AtOnce,
    population: Population::TopLevel,
    limits: &[],
    start_bound: REQUEST_BOUND,
    request_bound: REQUEST_BOUND,
    keeps_open: 0,
};

pub(crate) const BASEDPYRIGHT: Profile = Profile {
    name: super::basedpyright::LANGUAGE_SERVER,
    arguments: &["--stdio"],
    language_id: |_| "python",
    readiness: Readiness::AtOnce,
    population: Population::TopLevel,
    limits: &[Limit::DynamicDispatch],
    start_bound: REQUEST_BOUND,
    request_bound: LOAD_BOUND,
    keeps_open: 0,
};

/// Ruff organizes the imports of Python, which basedpyright offers no action for.
pub(crate) const RUFF: Profile = Profile { name: "ruff", arguments: &["server"], limits: &[], ..BASEDPYRIGHT };

const GOPLS: Profile = Profile {
    name: "gopls",
    arguments: &["serve"],
    language_id: |_| "go",
    readiness: Readiness::ProgressEnded,
    population: Population::TopLevel,
    limits: &[],
    start_bound: REQUEST_BOUND,
    request_bound: REQUEST_BOUND,
    keeps_open: 0,
};

pub(crate) const JDTLS: Profile = Profile {
    name: "jdtls",
    // Importing a build otherwise writes Eclipse metadata (.project, .classpath, .settings,
    // .factorypath) into the user's project; jdtls reads this choice only at startup.
    arguments: &["--jvm-arg=-Djava.import.generatesMetadataFilesAtProjectRoot=false"],
    language_id: |_| "java",
    readiness: Readiness::ServiceReady,
    population: Population::TopLevel,
    limits: &[],
    // A JVM that starts Eclipse on a loaded machine takes longer than one request may.
    start_bound: LOAD_BOUND,
    request_bound: LOAD_BOUND,
    keeps_open: 0,
};

const RUBY_LSP: Profile = Profile {
    name: "ruby-lsp",
    arguments: &[],
    language_id: |_| "ruby",
    readiness: Readiness::ProgressEnded,
    population: Population::RubyMembers,
    limits: &[Limit::DynamicDispatch],
    start_bound: LOAD_BOUND,
    request_bound: REQUEST_BOUND,
    keeps_open: 0,
};

pub(crate) const JSON: Profile = Profile {
    name: super::json::LANGUAGE_SERVER,
    arguments: &["--stdio"],
    language_id: |_| "json",
    readiness: Readiness::AtOnce,
    population: Population::TopLevel,
    limits: &[],
    start_bound: REQUEST_BOUND,
    request_bound: REQUEST_BOUND,
    keeps_open: 0,
};

pub(crate) const YAML: Profile = Profile {
    name: super::yaml::LANGUAGE_SERVER,
    arguments: &["--stdio"],
    language_id: |_| "yaml",
    readiness: Readiness::AtOnce,
    population: Population::TopLevel,
    limits: &[],
    start_bound: REQUEST_BOUND,
    request_bound: REQUEST_BOUND,
    keeps_open: 0,
};

#[cfg(test)]
pub(crate) const TY: Profile = Profile { name: "ty", ..RUFF };

impl Profile {
    /// Waits until the answers of the server are final. `Some`: they are not final, and this
    /// says why. A server that failed to load is final at once, and it is not ready.
    pub(super) fn wait_until_ready(
        &self,
        session: &mut Session,
        deadline: Instant,
        load_bound: Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<String>, NotStarted> {
        if self.readiness == Readiness::AtOnce {
            return Ok(None);
        }
        let failure = Cell::new(None);
        let progress = RefCell::new(Progress::default());
        let ready = session
            .wait_until(deadline, stop, &|told| match self.readiness {
                Readiness::Quiescent if says_quiescent(told) => {
                    failure.set(load_failure(told));
                    true
                }
                Readiness::ServiceReady => progress.borrow_mut().served_by(told),
                Readiness::ProgressEnded => progress.borrow_mut().settled_by(told),
                _ => false,
            })
            .map_err(not_started)?;
        if let Some(reason) = failure.take() {
            return Ok(Some(format!(
                "{} could not load the workspace: {reason}",
                self.name
            )));
        }
        Ok((!ready).then(|| {
            format!(
                "{} had not finished loading the workspace after {} ms",
                self.name,
                load_bound.as_millis()
            )
        }))
    }
}

/// A request that had no answer while the server started.
pub(super) fn not_started(none: NoAnswer) -> NotStarted {
    NotStarted::Failed(match none {
        NoAnswer::Stopped => "the question was stopped".to_owned(),
        NoAnswer::Failed(_, reason) => reason,
    })
}

/// The longest that a call waits for a server to load its workspace. The lifetime `call` owns
/// this wait: the server is started for the call and ends with it. A large Rust workspace runs
/// its build scripts and compiles its macros first, so loading gets as long as a check does.
pub(crate) const LOAD_BOUND: Duration = Duration::from_mins(15);

/// The notification of `rust-analyzer` that says what it is doing. It is sent when the client
/// asks for it in its capabilities.
const SERVER_STATUS: &str = "experimental/serverStatus";

/// Whether a notification says that the server has settled: it is quiescent, which is also so
/// when the workspace failed to load. What it reports is `load_failure`.
fn says_quiescent(told: &lsp_server::Notification) -> bool {
    told.method == SERVER_STATUS && told.params.get("quiescent") == Some(&serde_json::Value::Bool(true))
}

/// Whether jdtls says that it has imported the build and serves requests.
fn says_service_ready(told: &lsp_server::Notification) -> bool {
    told.method == "language/status" && told.params.get("type").and_then(serde_json::Value::as_str) == Some("ServiceReady")
}

/// The work-done progress that a server has begun and not yet ended.
#[derive(Default)]
struct Progress {
    begun: bool,
    served: bool,
    open: BTreeSet<String>,
}

impl Progress {
    /// Reads one notification; `true` once some work has begun and every begun piece has ended.
    fn settled_by(&mut self, told: &lsp_server::Notification) -> bool {
        if told.method != "$/progress" {
            return false;
        }
        let token = told
            .params
            .get("token")
            .map_or_else(String::new, ToString::to_string);
        match told
            .params
            .pointer("/value/kind")
            .and_then(serde_json::Value::as_str)
        {
            Some("begin") => {
                self.begun = true;
                self.open.insert(token);
            }
            Some("end") => {
                self.open.remove(&token);
            }
            _ => {}
        }
        self.begun && self.open.is_empty()
    }

    /// Reads one notification; `true` once jdtls has said it serves and no progress is open.
    fn served_by(&mut self, told: &lsp_server::Notification) -> bool {
        self.served |= says_service_ready(told);
        self.settled_by(told);
        self.served && self.open.is_empty()
    }
}

/// The reason that a settled server gives for having failed to load the workspace.
fn load_failure(told: &lsp_server::Notification) -> Option<String> {
    let error = told
        .params
        .get("health")
        .and_then(serde_json::Value::as_str)
        == Some("error");
    let message = told
        .params
        .get("message")
        .and_then(serde_json::Value::as_str);
    error.then(|| message.unwrap_or("the server reported an error").to_owned())
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
