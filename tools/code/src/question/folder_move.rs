//! Moving a folder: every file of it takes a new path, the language server that owns the imports
//! repairs them, and Code Belt repairs each text that leads to the folder by a path or by its full
//! dotted name. The check of the project that holds the files verifies the result.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{
    ChangeGap, ChangeIntent, ChangeMoveOutcome, EditRange, FileChange, Gap, Provider as Program, WorkspacePath,
};

use crate::provider::{Language, Replacement};
use crate::{Code, change, workspace};

use super::Ending;
use super::module_move::{Edits, unsupported};

mod dotted;
mod go;
mod joined;
mod paths;

/// The text of each file of the workspace that could name the folder.
type Texts = BTreeMap<WorkspacePath, String>;

/// A folder on its way to another path, and the files that go with it.
struct Folder<'f> {
    root: &'f Path,
    from: &'f WorkspacePath,
    to: &'f WorkspacePath,
    files: BTreeSet<WorkspacePath>,
}

impl Folder<'_> {
    /// The path of a file or folder after the move.
    fn moved(&self, path: &str) -> String {
        path.strip_prefix(self.from.as_str())
            .filter(|rest| rest.is_empty() || rest.starts_with('/'))
            .map_or_else(|| path.to_owned(), |rest| format!("{}{rest}", self.to))
    }

    /// The same folder under another name: no relative path from inside it changes.
    fn is_renamed_in_place(&self) -> bool {
        Path::new(self.from.as_str()).parent() == Path::new(self.to.as_str()).parent()
    }

    fn renames(&self) -> Result<change::Moves, Ending> {
        self.files
            .iter()
            .map(|from| {
                WorkspacePath::parse(&self.moved(from.as_str()))
                    .map(|to| (from.clone(), to))
                    .map_err(|_| change::malformed("a file of the folder has no path in the destination").into())
            })
            .collect()
    }

    fn languages(&self) -> BTreeSet<Language> {
        self.files
            .iter()
            .filter_map(|file| Language::of(Path::new(file.as_str())))
            .collect()
    }
}

impl Code {
    /// The plan of moving a folder with every file that Git does not ignore.
    pub(crate) fn folder_move(
        &self,
        from: &WorkspacePath,
        to: &WorkspacePath,
        stop: &dyn Fn() -> bool,
    ) -> Result<ChangeMoveOutcome, Ending> {
        let root = self.workspace.as_path();
        let (texts, unread) = workspace::texts_of(root, None, |_| true)?;
        let folder = admitted(root, from, to, &texts, &unread)?;
        let renames = folder.renames()?;
        let (mut edits, mut program) = (Edits::new(), None);
        for language in folder.languages() {
            let (more, by) = self.imports_of(language, &folder, &texts, stop)?;
            merge(&mut edits, more);
            program = program.or(by);
        }
        let mut gaps = Vec::new();
        if folder.languages().contains(&Language::TypeScript) {
            let (more, open) = change::folder_resolution(root, &renames, &flat(&edits), stop)?;
            merge(&mut edits, placed(more));
            gaps.extend(open.into_iter().map(|gap| ChangeGap::Search { gap }));
        }
        merge(&mut edits, dotted::edits(&folder, &texts)?);
        let (repaired, open) = paths::edits(&folder, &texts)?;
        merge(&mut edits, repaired);
        gaps.extend(open);
        let (joined, not_followed) = joined::edits(&folder, &texts)?;
        merge(&mut edits, joined);
        gaps.extend(crate::conventions::django::lost_tag_libraries(
            root, &renames,
        )?);
        gaps.extend(crate::conventions::django::renamed_app(from, to, &texts));
        edits.retain(|_, edits| !edits.is_empty());
        self.keep_style(&mut edits, renames.values(), stop)?;
        let read = edits.keys().chain(&folder.files).filter_map(|file| {
            let text = texts.get(file)?;
            Some((file.clone(), (text.clone(), blake3::hash(text.as_bytes()))))
        });
        let read = read.collect();
        let intent = ChangeIntent::Move { from: from.clone(), to: to.clone(), accept_gaps: false };
        let program =
            program.unwrap_or_else(|| Program { name: "code-belt".to_owned(), version: env!("CARGO_PKG_VERSION").to_owned() });
        let mut plan = super::actions::sealed_plan(root, &edits, &read, program, intent)?;
        plan.not_followed = not_followed;
        plan.file_changes = renames
            .into_iter()
            .map(|(from, to)| FileChange::Rename { from, to })
            .collect();
        let population = u32::try_from(texts.len()).unwrap_or(u32::MAX);
        Ok(ait_core::Outcome::settle(
            ait_core::Effected::Planned { plan },
            population,
            gaps,
        ))
    }

    /// The import edits that the owner of a language gives. A Go import names a folder by its path
    /// in the module and nothing else does, so its edits follow from the `go.mod`.
    fn imports_of(
        &self,
        language: Language,
        folder: &Folder<'_>,
        texts: &Texts,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Edits, Option<Program>), Ending> {
        if language == Language::Go {
            return Ok((go::edits(folder, texts)?, None));
        }
        let renames_only = matches!(language, Language::Rust | Language::Python);
        if renames_only && !folder.is_renamed_in_place() {
            return Err(unsupported(
                "the language server moves a folder of modules only to another name in the same folder".to_owned(),
            ));
        }
        self.folder_import_edits(language, (folder.from, folder.to), &folder.files, stop)
            .map(|(edits, program)| (edits, Some(program)))
    }
}

/// Adds the edits that touch no place an earlier owner already edits.
pub(super) fn merge(edits: &mut Edits, more: Edits) {
    let overlaps = |one: &EditRange, other: &EditRange| one.start() < other.end() && other.start() < one.end();
    for (file, more) in more {
        let known = edits.entry(file).or_default();
        for edit in more {
            if !known
                .iter()
                .any(|kept| kept.span == edit.span || overlaps(&kept.span, &edit.span))
            {
                known.push(edit);
            }
        }
    }
}

fn flat(edits: &Edits) -> Vec<code_contract::Edit> {
    let all = edits.values().flatten();
    let mut all: Vec<_> = all
        .map(|Replacement { span, new_text }| code_contract::Edit { span: span.clone(), new_text: new_text.clone() })
        .collect();
    all.sort_by(|left, right| (left.span.file(), left.span.start()).cmp(&(right.span.file(), right.span.start())));
    all
}

fn placed(edits: Vec<code_contract::Edit>) -> Edits {
    let mut placed = Edits::new();
    for code_contract::Edit { span, new_text } in edits {
        placed
            .entry(span.file().clone())
            .or_default()
            .push(Replacement { span, new_text });
    }
    placed
}

/// One replacement of the bytes `at` of a file.
pub(super) fn replacement(
    file: &WorkspacePath,
    text: &str,
    at: std::ops::Range<usize>,
    new_text: String,
) -> Result<Replacement, Ending> {
    let place = |offset| crate::pattern::position_of(text, offset);
    let span = EditRange::new(file.clone(), place(at.start), place(at.end)).map_err(|reason| change::malformed(&reason))?;
    Ok(Replacement { span, new_text })
}

/// A folder of text files that moves to a path that does not exist and is not inside it.
fn admitted<'f>(
    root: &'f Path,
    from: &'f WorkspacePath,
    to: &'f WorkspacePath,
    texts: &Texts,
    unread: &[Gap],
) -> Result<Folder<'f>, Ending> {
    let inside = |path: &WorkspacePath, folder: &WorkspacePath| Path::new(path.as_str()).starts_with(folder.as_str());
    if inside(to, from) || inside(from, to) {
        return Err(change::malformed("a folder moves to a path that is neither itself, inside it nor above it").into());
    }
    if root.join(to.as_str()).symlink_metadata().is_ok() {
        return Err(unsupported(format!("{to} already exists")));
    }
    let kept = unread.iter().find_map(|gap| match gap {
        Gap::UnreadableFile { file, reason } if inside(file, from) => Some(format!("{file} stays behind: {reason}")),
        _ => None,
    });
    if let Some(reason) = kept {
        return Err(unsupported(format!(
            "a change moves text files only, and {reason}"
        )));
    }
    let files: BTreeSet<_> = texts
        .keys()
        .filter(|file| inside(file, from))
        .cloned()
        .collect();
    if files.is_empty() {
        return Err(unsupported(format!(
            "{from} holds no file that Git does not ignore"
        )));
    }
    Ok(Folder { root, from, to, files })
}

#[cfg(test)]
#[path = "folder_move_tests.rs"]
mod tests;
