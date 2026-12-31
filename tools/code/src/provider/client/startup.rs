use super::super::Language;
use super::super::capability::Advertised;
use super::super::disk::Disk;
use super::super::failure::{Failure, failed};
use super::super::javascript_bundle::Bundle;
use super::super::profile::{Profile, not_started};
use super::super::uri::uri_of;
use super::options::{Analysed, ServerOptions, cargo_options, initial_settings, initialize_params, server_options};
use super::state::Provider;
#[cfg(test)]
use crate::clock::Clock;
use crate::describe::UNKNOWN_VERSION;
use crate::session::{Budget, NoAnswer, NotStarted, Session, SessionStartFailure, version_token};
use crate::workspace::Occurrence;
use code_contract::WorkspacePath;
use lsp_types::notification::{DidChangeConfiguration, DidOpenTextDocument, Initialized};
use lsp_types::request::{Initialize, Request};
use lsp_types::{
    DidChangeConfigurationParams, DidOpenTextDocumentParams, InitializeParams, InitializedParams, ServerInfo,
    TextDocumentIdentifier, TextDocumentItem, TextDocumentPositionParams,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

/// The first request, read for the one value that Code Belt uses from its answer. The whole answer
/// lists what the server can do, in a form that grows with each version of the protocol.
enum Start {}

impl Request for Start {
    type Params = InitializeParams;
    type Result = Started;
    const METHOD: &'static str = Initialize::METHOD;
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Started {
    server_info: Option<ServerInfo>,
    #[serde(default)]
    capabilities: Advertised,
}

/// The version that the server reports of itself.
fn reported_version(server_info: Option<ServerInfo>) -> String {
    server_info
        .and_then(|info| version_token(&info.version?))
        .unwrap_or_else(|| UNKNOWN_VERSION.to_owned())
}

/// A language server that runs from a pinned Node bundle.
struct Bundled {
    name: &'static str,
    runner: fn() -> Result<Bundle, NotStarted>,
    entry: &'static str,
    release: &'static str,
    /// Arguments that name the workspace or the bundle, in place of the profile's own.
    arguments: Option<fn(&Path, &Bundle) -> Vec<String>>,
}

fn bundled(name: &str) -> Option<Bundled> {
    use super::super::{angular, basedpyright, json, svelte, yaml};
    [
        Bundled {
            name: svelte::LANGUAGE_SERVER,
            runner: svelte::runner,
            entry: svelte::SERVER,
            release: svelte::RELEASE,
            arguments: None,
        },
        Bundled {
            name: basedpyright::LANGUAGE_SERVER,
            runner: basedpyright::runner,
            entry: basedpyright::SERVER,
            release: basedpyright::RELEASE,
            arguments: None,
        },
        Bundled {
            name: json::LANGUAGE_SERVER,
            runner: || Bundle::resolve(&json::PIN),
            entry: json::SERVER,
            release: json::RELEASE,
            arguments: None,
        },
        Bundled {
            name: yaml::LANGUAGE_SERVER,
            runner: || Bundle::resolve(&yaml::PIN),
            entry: yaml::SERVER,
            release: yaml::RELEASE,
            arguments: None,
        },
        Bundled {
            name: angular::LANGUAGE_SERVER,
            runner: || Bundle::resolve(&angular::PIN),
            entry: angular::SERVER,
            release: angular::RELEASE,
            arguments: Some(angular::arguments),
        },
    ]
    .into_iter()
    .find(|server| server.name == name)
}

fn start_session(root: &Path, profile: &Profile, options: &ServerOptions) -> Result<Session, SessionStartFailure> {
    let Some(server) = bundled(profile.name) else {
        let data = options
            .data_folder
            .as_ref()
            .map(|folder| {
                folder.path.to_str().ok_or_else(|| {
                    SessionStartFailure::BeforeStart(NotStarted::Failed(
                        "the server's data folder is not UTF-8".to_owned(),
                    ))
                })
            })
            .transpose()?;
        let arguments: Vec<&str> = profile
            .arguments
            .iter()
            .copied()
            .chain(data.into_iter().flat_map(|folder| ["-data", folder]))
            .collect();
        return Session::start(
            root,
            profile.name,
            &arguments,
            Budget::after(profile.start_bound),
            options
                .build_folder
                .as_ref()
                .map(|folder| folder.path.as_path()),
        );
    };
    let runner = (server.runner)()?;
    let owned = server.arguments.map(|arguments| arguments(root, &runner));
    let arguments: Vec<&str> = owned.as_ref().map_or_else(
        || profile.arguments.to_vec(),
        |owned| owned.iter().map(String::as_str).collect(),
    );
    Session::start_bundle(
        root,
        &runner.node,
        runner.entry(server.entry),
        &arguments,
        Budget::after(profile.start_bound),
    )
}

fn admitted_version(profile: &Profile, info: Option<ServerInfo>) -> Result<String, NotStarted> {
    use super::super::basedpyright;
    let reported = info.as_ref().and_then(|info| info.version.as_deref());
    if profile.name == basedpyright::LANGUAGE_SERVER && reported != Some(basedpyright::RELEASE) {
        return Err(NotStarted::Failed(
            "basedpyright LSP did not report the pinned version".to_owned(),
        ));
    }
    Ok(bundled(profile.name).map_or_else(
        || reported_version(info),
        |server| server.release.to_owned(),
    ))
}

struct Initialization {
    not_ready: Option<String>,
    version: String,
    capabilities: Advertised,
}

fn initialize(
    session: &mut Session,
    root: &Path,
    profile: &Profile,
    options: &mut ServerOptions,
    load_budget: Budget,
    load_bound: Duration,
    stop: &dyn Fn() -> bool,
) -> Result<Initialization, NotStarted> {
    // Cargo resolution follows process admission so a missing server keeps its own verdict.
    if let Some(folder) = options
        .build_folder
        .as_ref()
        .map(|folder| folder.path.as_path())
    {
        let (payload, workspace_lock_absent) =
            cargo_options(root, folder, options.nested.as_deref(), stop).map_err(NotStarted::Failed)?;
        options.workspace_lock_absent = workspace_lock_absent;
        options.payload = Some(payload);
    }
    let folder = uri_of(root).ok_or_else(|| NotStarted::Failed("the workspace folder has no URI".to_owned()))?;
    let Started { server_info, capabilities } = session
        .request::<Start>(
            initialize_params(folder, options.payload.take(), profile.readiness),
            stop,
        )
        .map_err(not_started)?;
    session.bind(profile.request_bound);
    session
        .notify::<Initialized>(InitializedParams {})
        .map_err(NotStarted::Failed)?;
    if let Some(settings) = initial_settings(profile) {
        session
            .notify::<DidChangeConfiguration>(DidChangeConfigurationParams { settings })
            .map_err(NotStarted::Failed)?;
    }
    let not_ready = profile.wait_until_ready(session, load_budget.deadline(), load_bound, stop)?;
    let version = admitted_version(profile, server_info)?;
    Ok(Initialization { not_ready, version, capabilities })
}

impl Provider {
    /// Starts the server for the workspace, learns its version, and waits until its answers
    /// are final, for at most `load_bound`. A server that is still loading at the bound is
    /// started and not ready: it is asked nothing, and each occurrence is a gap.
    #[cfg(test)]
    pub(crate) fn start(
        root: &Path,
        profile: &'static Profile,
        load_bound: Duration,
        stop: &dyn Fn() -> bool,
        clock: &dyn Clock,
    ) -> Result<Self, SessionStartFailure> {
        let load_budget = Budget::until(clock.now() + load_bound);
        Self::start_with_budget(
            root,
            profile,
            load_budget,
            load_bound,
            Analysed::default(),
            stop,
        )
    }

    pub(crate) fn start_with_budget(
        root: &Path,
        profile: &'static Profile,
        load_budget: Budget,
        load_bound: Duration,
        analysed: Analysed<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, SessionStartFailure> {
        // What the server reads from here on is told to it when it changes.
        let disk = Disk::of(root, profile);
        let mut options = server_options(root, profile, analysed)?;
        let mut session = start_session(root, profile, &options)?.with_bound(profile.start_bound);
        let Initialization { not_ready, version, capabilities } = match initialize(
            &mut session,
            root,
            profile,
            &mut options,
            load_budget,
            load_bound,
            stop,
        ) {
            Ok(initialized) => initialized,
            Err(failure) => return Err(session.failed_start(failure)),
        };
        Ok(Self {
            session,
            opened: HashMap::new(),
            root: root.to_path_buf(),
            home: root.to_path_buf(),
            profile,
            not_ready,
            version,
            capabilities,
            carried: HashMap::new(),
            disk,
            workspace_lock_absent: options.workspace_lock_absent,
            project_digest: options.project_digest,
            _cache: options.build_folder.or(options.data_folder),
            prefetched: HashMap::new(),
            defined: HashMap::new(),
        })
    }

    /// Gives the server the text that Code Belt read, so both judge the same bytes.
    pub(in crate::provider) fn open(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        if stop() {
            return Err(Failure::Cancelled);
        }
        let given = blake3::hash(text.as_bytes());
        self.take_back(file)?;
        match self.opened.get(file) {
            Some(open) if *open == given => return Ok(()),
            Some(_) => self.close(std::slice::from_ref(file)).map_err(failed)?,
            None => {}
        }
        let language = (self.profile.language_id)(Path::new(file.as_str()));
        self.session
            .notify_stoppable::<DidOpenTextDocument>(
                DidOpenTextDocumentParams {
                    text_document: TextDocumentItem {
                        uri: self.uri(file)?,
                        language_id: language.to_owned(),
                        version: 1,
                        text: text.to_owned(),
                    },
                },
                stop,
            )
            .map_err(|failure| match failure {
                NoAnswer::Stopped => Failure::Cancelled,
                NoAnswer::Failed(_, reason) => failed(reason),
            })?;
        self.opened.insert(file.clone(), given);
        self.documents_changed();
        Ok(())
    }

    pub(in crate::provider) fn place(
        &self,
        file: &WorkspacePath,
        at: &Occurrence,
    ) -> Result<TextDocumentPositionParams, Failure> {
        let java = Language::of(Path::new(file.as_str())) == Some(Language::Java);
        self.position(file, if java { at.inside() } else { at.place() })
    }

    /// The place `(line, UTF-16 unit)` in `file`, as a request names it.
    pub(in crate::provider) fn position(
        &self,
        file: &WorkspacePath,
        (line, character): (u32, u32),
    ) -> Result<TextDocumentPositionParams, Failure> {
        Ok(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier { uri: self.uri(file)? },
            position: lsp_types::Position { line, character },
        })
    }
}
