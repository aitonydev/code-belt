use super::super::lockfile;
use super::super::profile::{Profile, Readiness};
use super::super::rust_project::Project;
use crate::cache;
use crate::session::NotStarted;
use lsp_types::{
    ClientCapabilities, CodeActionCapabilityResolveSupport, CodeActionClientCapabilities, CodeActionKindLiteralSupport,
    CodeActionLiteralSupport, DiagnosticClientCapabilities, DocumentSymbolClientCapabilities, InitializeParams,
    ReferenceClientCapabilities, TextDocumentClientCapabilities, WorkspaceClientCapabilities, WorkspaceFolder,
};
use std::path::{Path, PathBuf};

fn rust_build_folder(root: &Path) -> Result<cache::Folder, NotStarted> {
    cache::prepare_build_folder(root)
        .map_err(|error| {
            NotStarted::Failed(format!(
                "the server's build folder could not be prepared: {error}"
            ))
        })?
        .ok_or_else(|| NotStarted::Failed("set XDG_CACHE_HOME or HOME: the server needs a folder for its build".to_owned()))
}

fn jdtls_data_folder(root: &Path) -> Result<cache::Folder, NotStarted> {
    cache::prepare_jdtls_folder(root)
        .map_err(|error| {
            NotStarted::Failed(format!(
                "the server's data folder could not be prepared: {error}"
            ))
        })?
        .ok_or_else(|| NotStarted::Failed("set XDG_CACHE_HOME or HOME: the server needs a folder for its data".to_owned()))
}

/// What this client can do in the workspace: answer configuration, name its folders, and take a
/// rename that renames a file, as jdtls renames the file of a public class. jdtls offers that only
/// to a client that names all three kinds; Code Belt refuses a create or delete.
fn workspace() -> WorkspaceClientCapabilities {
    WorkspaceClientCapabilities {
        configuration: Some(true),
        workspace_folders: Some(true),
        // jdtls plans the move of a file or a package only for a client that says it asks.
        file_operations: Some(lsp_types::WorkspaceFileOperationsClientCapabilities {
            will_rename: Some(true),
            ..lsp_types::WorkspaceFileOperationsClientCapabilities::default()
        }),
        workspace_edit: Some(lsp_types::WorkspaceEditClientCapabilities {
            document_changes: Some(true),
            resource_operations: Some(vec![
                lsp_types::ResourceOperationKind::Create,
                lsp_types::ResourceOperationKind::Rename,
                lsp_types::ResourceOperationKind::Delete,
            ]),
            ..lsp_types::WorkspaceEditClientCapabilities::default()
        }),
        ..WorkspaceClientCapabilities::default()
    }
}

/// The first request: the workspace folder, what this client can do, and the server's options.
// jdtls imports a build only from `rootUri`, which the protocol keeps beside workspace folders.
#[expect(deprecated, reason = "jdtls reads the workspace only from rootUri")]
pub(super) fn initialize_params(
    folder: lsp_types::Uri,
    options: Option<serde_json::Value>,
    readiness: Readiness,
) -> InitializeParams {
    InitializeParams {
        process_id: Some(std::process::id()),
        root_uri: Some(folder.clone()),
        workspace_folders: Some(vec![WorkspaceFolder {
            uri: folder,
            name: "workspace".to_owned(),
        }]),
        capabilities: ClientCapabilities {
            workspace: Some(workspace()),
            text_document: Some(TextDocumentClientCapabilities {
                references: Some(ReferenceClientCapabilities::default()),
                document_symbol: Some(DocumentSymbolClientCapabilities {
                    hierarchical_document_symbol_support: Some(true),
                    ..DocumentSymbolClientCapabilities::default()
                }),
                code_action: Some(CodeActionClientCapabilities {
                    code_action_literal_support: Some(CodeActionLiteralSupport {
                        code_action_kind: CodeActionKindLiteralSupport {
                            value_set: vec![
                                "quickfix".to_owned(),
                                "refactor".to_owned(),
                                "refactor.extract".to_owned(),
                                "refactor.inline".to_owned(),
                                "refactor.rewrite".to_owned(),
                                "source".to_owned(),
                                "source.organizeImports".to_owned(),
                            ],
                        },
                    }),
                    data_support: Some(true),
                    resolve_support: Some(CodeActionCapabilityResolveSupport { properties: vec!["edit".to_owned()] }),
                    ..CodeActionClientCapabilities::default()
                }),
                // rust-analyzer computes the diagnostics of every open file, and sends them, for a
                // client that does not say that it asks for them.
                diagnostic: (readiness == Readiness::Quiescent).then(DiagnosticClientCapabilities::default),
                ..TextDocumentClientCapabilities::default()
            }),
            // gopls and ruby-lsp report loading through work-done progress only when asked.
            window: Some(lsp_types::WindowClientCapabilities {
                work_done_progress: Some(true),
                ..lsp_types::WindowClientCapabilities::default()
            }),
            // Only rust-analyzer reads this; it then says when it is quiescent.
            experimental: Some(serde_json::json!({ "serverStatusNotification": true })),
            ..ClientCapabilities::default()
        },
        initialization_options: options,
        ..InitializeParams::default()
    }
}

/// A reference in code behind any Cargo feature is part of the source a question is about, so
/// rust-analyzer loads every feature rather than only the default ones. Cache priming indexes every
/// crate before the server says it is quiescent, so indexing is spent in the load wait and not in
/// the first question, whose bound is much shorter.
fn quiescent_options(analysis: &Path, lock: Option<lockfile::ExternalLock>) -> serde_json::Value {
    let cargo = if let Some(lock) = lock {
        serde_json::json!({
            "targetDir": analysis,
            "features": "all",
            "sysroot": lock.sysroot,
            "extraEnv": {
                "CARGO_RESOLVER_LOCKFILE_PATH": lock.path,
                "CARGO_NET_OFFLINE": "true",
                "RUSTUP_TOOLCHAIN": lock.sysroot,
            },
        })
    } else {
        serde_json::json!({ "targetDir": analysis, "features": "all" })
    };
    serde_json::json!({
        "checkOnSave": false,
        "cachePriming": { "enable": true },
        "cargo": cargo,
    })
}

/// What rust-analyzer analyses in place of the Cargo workspace of the root.
#[derive(Clone, Copy, Default)]
pub(crate) struct Analysed<'a> {
    pub(crate) project: Option<&'a Project>,
    pub(crate) nested: Option<&'a Path>,
}

/// The options of a server that reads a Cargo workspace, once Cargo has resolved it, and the lock that
/// the workspace of the root lacks.
pub(super) fn cargo_options(
    root: &Path,
    analysis: &Path,
    nested: Option<&Path>,
    stop: &dyn Fn() -> bool,
) -> Result<(serde_json::Value, Option<PathBuf>), String> {
    let Some(nested) = nested else {
        let lock = lockfile::check(root, analysis, stop)?;
        let absent = lock.as_ref().map(|lock| lock.workspace_lock.clone());
        return Ok((quiescent_options(analysis, lock), absent));
    };
    let folder = root.join(nested);
    let lock = lockfile::check_nested(&folder, analysis, stop)?;
    let mut options = quiescent_options(analysis, lock);
    if let Some(options) = options.as_object_mut() {
        let linked = serde_json::json!([folder.join("Cargo.toml")]);
        options.insert("linkedProjects".to_owned(), linked);
    }
    Ok((options, None))
}

pub(super) fn server_options(root: &Path, profile: &Profile, analysed: Analysed<'_>) -> Result<ServerOptions, NotStarted> {
    if profile.readiness == Readiness::Quiescent {
        return rust_options(root, analysed);
    }
    let payload = match profile.name {
        super::super::json::LANGUAGE_SERVER => Some(serde_json::json!({ "handledSchemaProtocols": [] })),
        super::super::svelte::LANGUAGE_SERVER => Some(serde_json::json!({ "isTrusted": false })),
        // Without it jdtls gives no definition for a type of the JDK or of a library jar; with it,
        // a `jdt://` location, which is outside the workspace.
        name if name == super::super::profile::JDTLS.name => Some(serde_json::json!({
            "extendedClientCapabilities": { "classFileContentsSupport": true }
        })),
        _ => None,
    };
    let data_folder = (profile.name == super::super::profile::JDTLS.name)
        .then(|| jdtls_data_folder(root))
        .transpose()?;
    Ok(ServerOptions { payload, data_folder, ..ServerOptions::default() })
}

fn rust_options(root: &Path, analysed: Analysed<'_>) -> Result<ServerOptions, NotStarted> {
    if let Some(nested) = analysed.nested {
        return Ok(ServerOptions {
            build_folder: Some(rust_build_folder(&root.join(nested))?),
            nested: Some(nested.to_path_buf()),
            ..ServerOptions::default()
        });
    }
    let admitted = analysed.project;
    let current = admitted
        .is_none()
        .then(|| Project::read(root))
        .transpose()
        .map_err(NotStarted::Failed)?
        .flatten();
    if let Some(project) = admitted.or(current.as_ref()) {
        return Ok(ServerOptions {
            payload: Some(project.options()),
            project_digest: Some(project.digest),
            ..ServerOptions::default()
        });
    }
    Ok(ServerOptions { build_folder: Some(rust_build_folder(root)?), ..ServerOptions::default() })
}

#[derive(Default)]
pub(super) struct ServerOptions {
    pub(super) payload: Option<serde_json::Value>,
    pub(super) workspace_lock_absent: Option<PathBuf>,
    pub(super) build_folder: Option<cache::Folder>,
    /// The folder that jdtls keeps its index of the workspace in, which Code Belt owns and bounds.
    pub(super) data_folder: Option<cache::Folder>,
    pub(super) project_digest: Option<blake3::Hash>,
    /// The nested Cargo workspace that the server loads in place of the root's.
    pub(super) nested: Option<PathBuf>,
}

pub(super) fn initial_settings(profile: &Profile) -> Option<serde_json::Value> {
    match profile.name {
        super::super::json::LANGUAGE_SERVER => Some(serde_json::json!({
            "json": { "validate": { "enable": true } }
        })),
        super::super::yaml::LANGUAGE_SERVER => Some(serde_json::json!({
            "yaml": { "validate": true, "schemaStore": { "enable": false } }
        })),
        _ => None,
    }
}
