//! The pinned TypeScript 6 server with the Volar plugins of Vue, Astro and MDX. Told their file
//! extensions, it holds component files in its projects as TypeScript, so its edits reach into
//! them at their own places. TypeScript 7 has no plugin API, which is why this is a server of its
//! own beside tsrs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use code_contract::WorkspacePath;
use lsp_types::{Position, Range, TextEdit};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::session::{Budget, SessionEnd, SessionStartFailure, TsServer};

use super::failure::{Failure, failed};
use super::javascript_bundle::{Bundle, BundlePin, BundleSelection};
use super::rename::{Replacement, placed_in};
use super::text::{Lines, byte_range};

pub(crate) const LANGUAGE_SERVER: &str = "tsserver-components";
const RELEASE: &str = "6.0.3";
const PIN: BundlePin = BundlePin {
    location: "CODE_BELT_COMPONENTS_DIR",
    package: None,
    files: 2821,
    bytes: 43_768_340,
    digest: [
        0xaf, 0xa3, 0x23, 0x67, 0xaa, 0x67, 0x0c, 0x65, 0xfa, 0xf2, 0x17, 0xdb, 0x21, 0xb2, 0x97, 0x59, 0x2c, 0xc5, 0xa8, 0x38,
        0xce, 0x3e, 0xaa, 0xc5, 0x01, 0x1a, 0x07, 0x70, 0x02, 0xbd, 0xb0, 0x17,
    ],
};

/// The extensions of the component files that the plugins read.
const EXTENSIONS: [&str; 3] = ["vue", "astro", "mdx"];

/// The plugins load from the bundle's own `node_modules`, beside the server.
const FLAGS: &[&str] = &[
    "--globalPlugins",
    "@vue/typescript-plugin,@astrojs/ts-plugin,@mdx-js/typescript-plugin",
    "--disableAutomaticTypingAcquisition",
    "--noGetErrOnBackgroundUpdate",
];

/// The script kind that lets the plugin decide, as VS Code declares component extensions.
const DEFERRED: u8 = 7;

mod refactors;

pub(crate) use refactors::PREFIX as REFACTORING;

type Edits = BTreeMap<WorkspacePath, Vec<Replacement>>;

/// Reads the text of a file that an edit names.
pub(crate) type Read<'r> = &'r dyn Fn(&WorkspacePath) -> Result<String, Failure>;

pub(crate) fn inspect() -> BundleSelection {
    super::javascript_bundle::inspect(&PIN, RELEASE)
}

/// Whether the environment names a bundle. It does not check the bundle, which starting it does.
pub(crate) fn is_selected() -> bool {
    std::env::var_os(PIN.location).is_some()
}

pub(crate) fn identity() -> code_contract::Provider {
    code_contract::Provider { name: LANGUAGE_SERVER.to_owned(), version: RELEASE.to_owned() }
}

/// Whether a file is one the plugins read.
pub(crate) fn is_component(file: &WorkspacePath) -> bool {
    Path::new(file.as_str())
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| EXTENSIONS.contains(&extension))
}

/// Whether the plugin reads all of a component file that can name code. MDX prose and fenced
/// code can mention a name that the plugin does not read, so an MDX file keeps its gap.
pub(crate) fn reads_whole(file: &WorkspacePath) -> bool {
    is_component(file)
        && !Path::new(file.as_str())
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("mdx"))
}

/// A started server, configured to hold component files, for one question.
pub(crate) struct ComponentServer {
    server: TsServer,
    root: PathBuf,
    sequence: u32,
}

impl ComponentServer {
    pub(crate) fn start(root: &Path, budget: Budget) -> Result<Self, SessionStartFailure> {
        let bundle = Bundle::resolve(&PIN)?;
        let server = TsServer::start_with(
            root,
            &bundle.node,
            bundle.entry("node_modules/typescript/lib/tsserver.js"),
            FLAGS,
            budget,
        )?;
        Ok(Self { server, root: root.to_owned(), sequence: 0 })
    }

    pub(crate) fn end(self, budget: Budget) -> SessionEnd {
        self.server.end(budget)
    }

    fn ask(&mut self, command: &str, arguments: &Value, stop: &dyn Fn() -> bool) -> Result<Option<Value>, Failure> {
        self.sequence += 1;
        self.server
            .request(self.sequence, command, arguments, stop)
            .map_err(Failure::from)
    }

    /// Tells the server the component extensions, opens each of `components`, and then opens
    /// `file`, which loads its project. A component file takes its script kind when the project
    /// first loads it, and the Astro plugin leaves it to the client: a page that the project loaded
    /// before the client opened it is read as plain TypeScript, so a child expression of its
    /// template reads as type syntax and names no use.
    pub(crate) fn open(
        &mut self,
        file: &WorkspacePath,
        components: &[&WorkspacePath],
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        let extensions: Vec<Value> = EXTENSIONS
            .iter()
            .map(|extension| json!({ "extension": extension, "isMixedContent": false, "scriptKind": DEFERRED }))
            .collect();
        let preferences = json!({ "providePrefixAndSuffixTextForRename": true });
        self.ask(
            "configure",
            &json!({ "extraFileExtensions": extensions, "preferences": preferences }),
            stop,
        )?;
        for opened in components.iter().copied().chain(std::iter::once(file)) {
            let path = self.root.join(opened.as_str());
            self.ask("open", &open_arguments(&path, opened), stop)?;
        }
        Ok(())
    }

    /// The workspace files of the project that holds `file`.
    pub(crate) fn project_files(
        &mut self,
        file: &WorkspacePath,
        stop: &dyn Fn() -> bool,
    ) -> Result<BTreeSet<WorkspacePath>, Failure> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Info {
            file_names: Vec<String>,
        }
        let arguments = json!({ "file": self.root.join(file.as_str()), "needFileNameList": true });
        let body = self
            .ask("projectInfo", &arguments, stop)?
            .ok_or_else(|| failed("the component server gave no project".to_owned()))?;
        let info: Info = serde_json::from_value(body).map_err(|error| failed(error.to_string()))?;
        Ok(info
            .file_names
            .iter()
            .filter_map(|name| workspace_file(&self.root, name))
            .collect())
    }

    /// The edits of renaming the symbol at `at` in `file` from `spelled` to `new_name`, placed in
    /// the texts that `read` gives. Each must replace the old name.
    pub(crate) fn rename(
        &mut self,
        (file, at): (&WorkspacePath, Position),
        (spelled, new_name): (&str, &str),
        read: Read<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Edits, Failure> {
        #[derive(Deserialize)]
        struct Body {
            locs: Vec<Located>,
        }
        #[derive(Deserialize)]
        struct Located {
            file: String,
            locs: Vec<Location>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Location {
            start: Place,
            end: Place,
            prefix_text: Option<String>,
            suffix_text: Option<String>,
        }
        let arguments = json!({
            "file": self.root.join(file.as_str()),
            "line": at.line + 1,
            "offset": at.character + 1,
            "findInStrings": false,
            "findInComments": false,
        });
        let body = self
            .ask("rename", &arguments, stop)?
            .ok_or_else(|| failed("the component server gave no rename".to_owned()))?;
        let body: Body = serde_json::from_value(body).map_err(|error| failed(error.to_string()))?;
        let by_file = body
            .locs
            .into_iter()
            .map(|located| {
                let edits = located
                    .locs
                    .into_iter()
                    .map(|location| TextEdit {
                        range: Range { start: location.start.position(), end: location.end.position() },
                        new_text: format!(
                            "{}{new_name}{}",
                            location.prefix_text.unwrap_or_default(),
                            location.suffix_text.unwrap_or_default()
                        ),
                    })
                    .collect();
                (located.file, edits)
            })
            .collect();
        placed(&self.root, by_file, read, &|_, old| old == spelled)
    }
    /// The edits that repair the imports of the component files when `from` moves to `to`, placed
    /// in the texts that `read` gives. Edits of other files are the TypeScript server's, and are
    /// left out. Each must replace a text that spells `stem`, the name of the moved file.
    pub(crate) fn move_edits(
        &mut self,
        (from, to): (&WorkspacePath, &WorkspacePath),
        stem: &str,
        read: Read<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Edits, Failure> {
        let arguments = json!({
            "oldFilePath": self.root.join(from.as_str()),
            "newFilePath": self.root.join(to.as_str()),
        });
        let body = self
            .ask("getEditsForFileRename", &arguments, stop)?
            .unwrap_or_else(|| Value::Array(Vec::new()));
        let changed: Vec<Changed> = serde_json::from_value(body).map_err(|error| failed(error.to_string()))?;
        let of_components = changed
            .into_iter()
            .filter(|changed| workspace_file(&self.root, &changed.file_name).is_some_and(|file| is_component(&file)));
        placed(&self.root, by_file(of_components), read, &|_, old| {
            stem == "index" || old.contains(stem)
        })
    }
}

/// The changes of one file, as the server writes them.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Changed {
    file_name: String,
    text_changes: Vec<Change>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Change {
    start: Place,
    end: Place,
    new_text: String,
}

fn by_file(changed: impl IntoIterator<Item = Changed>) -> Vec<(String, Vec<TextEdit>)> {
    let edit = |change: Change| TextEdit {
        range: Range { start: change.start.position(), end: change.end.position() },
        new_text: change.new_text,
    };
    changed
        .into_iter()
        .map(|changed| {
            (
                changed.file_name,
                changed.text_changes.into_iter().map(edit).collect(),
            )
        })
        .collect()
}

/// The edits of each file, placed in the text `read` gives of it. A file outside the workspace
/// is never edited, and an edit whose replaced text `replaces` does not accept fails the whole
/// answer: a plugin that maps a place wrongly must not write it.
fn placed(
    root: &Path,
    by_file: Vec<(String, Vec<TextEdit>)>,
    read: Read<'_>,
    replaces: &dyn Fn(&WorkspacePath, &str) -> bool,
) -> Result<Edits, Failure> {
    let mut placed = Edits::new();
    for (name, edits) in by_file.into_iter().filter(|(_, edits)| !edits.is_empty()) {
        let file = workspace_file(root, &name).ok_or_else(|| {
            failed(format!(
                "the component server edits {name}, outside the workspace"
            ))
        })?;
        let text = read(&file)?;
        let lines = Lines::of(&text);
        let misplaced = edits.iter().find(|edit| {
            byte_range(&lines, edit.range)
                .and_then(|bytes| text.get(bytes))
                .is_none_or(|old| !replaces(&file, old))
        });
        if let Some(edit) = misplaced {
            let at = edit.range.start;
            return Err(failed(format!(
                "the component server edit at {file}:{}:{} does not replace what it names",
                at.line + 1,
                at.character + 1
            )));
        }
        placed
            .entry(file.clone())
            .or_default()
            .extend(placed_in(&file, &text, edits)?);
    }
    Ok(placed)
}

/// The arguments of opening a file. An Astro page is TSX: its generated code is JSX.
fn open_arguments(path: &Path, file: &WorkspacePath) -> Value {
    let astro = Path::new(file.as_str())
        .extension()
        .is_some_and(|extension| extension == "astro");
    if astro {
        json!({ "file": path, "scriptKindName": "TSX" })
    } else {
        json!({ "file": path })
    }
}

fn workspace_file(root: &Path, name: &str) -> Option<WorkspacePath> {
    Path::new(name)
        .strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .and_then(|relative| WorkspacePath::parse(relative).ok())
}

/// A place as the server counts it: lines and UTF-16 columns, from 1.
#[derive(Deserialize)]
struct Place {
    line: u32,
    offset: u32,
}

impl Place {
    const fn position(&self) -> Position {
        Position { line: self.line.saturating_sub(1), character: self.offset.saturating_sub(1) }
    }
}

#[cfg(test)]
#[path = "components_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/process/internal/component_server.rs"]
mod process;
