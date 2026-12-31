//! The uses of a Rust symbol in what the build scripts of the workspace wrote. `include!` compiles
//! such a file with its package, but it stands in the build folder, outside the workspace. The
//! rust-analyzer of Rust 1.100 lists no use there of a private item, though it defines the name when
//! it is asked at the place, so Code Belt asks at each place that spells the name.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use lsp_types::request::GotoDefinition;
use lsp_types::{
    GotoDefinitionParams, GotoDefinitionResponse, Location, PartialResultParams, Position, TextDocumentIdentifier,
    TextDocumentPositionParams, WorkDoneProgressParams,
};

use super::failure::{Failure, failed};
use super::listing::Listed;
use super::uri::{file_in, uri_of};
use super::{Language, Provider, Question};
use crate::session::NoAnswer;
use crate::workspace::{self, Occurrence};

/// How rust-analyzer says that it does not compile a file, which an earlier build left behind.
const NOT_COMPILED: &str = "file not found";

impl Provider {
    /// Lists each place `path:line` that names the target in a file that a build script wrote, when
    /// the server listed none and no other use decides the question.
    pub(super) fn list_uses_in_build_output(
        &mut self,
        question: &Question<'_>,
        listed: &mut Listed,
        evidence: &super::Evidence,
    ) -> Result<(), Failure> {
        if !self.serves(Language::Rust) || !listed.1.is_empty() {
            return Ok(());
        }
        let generated = evidence.generated.get_or_init(|| {
            written_by_build_scripts(&self.home)
                .into_iter()
                .filter_map(|path| {
                    let text = std::fs::read_to_string(&path).ok()?;
                    Some((path, text))
                })
                .collect()
        });
        let spelled = generated
            .iter()
            .flat_map(|(path, text)| spelled_in(path, text, question));
        for (path, occurrence) in spelled {
            if self.names_the_target(question, &path, &occurrence)? {
                listed
                    .1
                    .insert(format!("{}:{}", path.display(), occurrence.position.line));
            }
        }
        Ok(())
    }

    /// Whether the server defines the name at a place of an outside file as the target. A place that
    /// it cannot judge counts as one, unless it does not compile the file.
    fn names_the_target(&mut self, question: &Question<'_>, path: &Path, at: &Occurrence) -> Result<bool, Failure> {
        let uri = uri_of(path).ok_or_else(|| failed("a generated file has no URI"))?;
        let (line, character) = at.place();
        let params = GotoDefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri },
                position: Position { line, character },
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        let places = match self
            .session
            .request::<GotoDefinition>(params, question.stop)
        {
            Ok(answer) => answer.map_or_else(Vec::new, places_of),
            Err(NoAnswer::Stopped) => return Err(Failure::Cancelled),
            Err(NoAnswer::Failed(_, reason)) => return Ok(!reason.contains(NOT_COMPILED)),
        };
        Ok(places.iter().any(|place| {
            file_in(&self.home, &place.uri).is_ok_and(|file| file == *question.target_file)
                && question
                    .declarations
                    .iter()
                    .any(|at| at.place() == (place.range.start.line, place.range.start.character))
        }))
    }
}

/// The places in the code of a generated file that spell the name of the target.
fn spelled_in(path: &Path, text: &str, question: &Question<'_>) -> Vec<(PathBuf, Occurrence)> {
    let found = text
        .contains(question.name)
        .then(|| workspace::examine(text.to_owned(), question.target_file, question.name))
        .flatten();
    let occurrences = found.map_or_else(Vec::new, |found| found.occurrences);
    occurrences
        .into_iter()
        .filter(|occurrence| occurrence.is_code)
        .map(|occurrence| (path.to_owned(), occurrence))
        .collect()
}

fn places_of(answer: GotoDefinitionResponse) -> Vec<Location> {
    match answer {
        GotoDefinitionResponse::Scalar(place) => vec![place],
        GotoDefinitionResponse::Array(places) => places,
        GotoDefinitionResponse::Link(links) => links
            .into_iter()
            .map(|link| Location { uri: link.target_uri, range: link.target_selection_range })
            .collect(),
    }
}

/// The Rust files in the output folders of the workspace's own packages. Cargo names such a folder
/// `build/<package>-<hash>/out`, or `build/<package>/<hash>/out` from Rust 1.100.
fn written_by_build_scripts(root: &Path) -> Vec<PathBuf> {
    let Some(builds) = crate::cache::build_folder_of(root).map(|folder| folder.join("debug/build")) else {
        return Vec::new();
    };
    let Ok(folders) = std::fs::read_dir(builds) else {
        return Vec::new();
    };
    let packages = packages_with_a_build_script(root);
    let is_ours = |folder: &str| {
        packages.iter().any(|package| {
            folder
                .strip_prefix(package.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        })
    };
    folders
        .flatten()
        .filter(|folder| folder.file_name().to_str().is_some_and(is_ours))
        .flat_map(|folder| {
            ignore::WalkBuilder::new(folder.path())
                .standard_filters(false)
                .build()
        })
        .flatten()
        .map(ignore::DirEntry::into_path)
        .filter(|path| {
            path.extension().is_some_and(|extension| extension == "rs")
                && path.components().any(|part| part.as_os_str() == "out")
        })
        .collect()
}

/// The names of the packages of the workspace whose manifest names a build script or stands beside
/// a `build.rs`.
fn packages_with_a_build_script(root: &Path) -> BTreeSet<String> {
    let manifests = workspace::entries(root)
        .into_iter()
        .flatten()
        .filter(|entry| entry.file_name() == "Cargo.toml");
    manifests
        .filter_map(|entry| {
            let manifest: toml_edit::DocumentMut = std::fs::read_to_string(entry.path()).ok()?.parse().ok()?;
            let package = manifest.get("package")?;
            let builds = package.get("build").is_some() || entry.path().with_file_name("build.rs").is_file();
            builds
                .then(|| package.get("name")?.as_str().map(str::to_owned))
                .flatten()
        })
        .collect()
}
