//! The walks of the workspace: the source files that Git does not ignore, and the source lists of
//! a scope.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use code_contract::{Gap, LanguageName, Refusal, WorkspacePath};
use ignore::{WalkBuilder, WalkState};

use crate::provider::Language;
use crate::syntax::formats::Format;

use super::gap::{NOT_REGULAR, walk_gap};
use super::link::unread_language;
use super::listing::entries;
use super::text::text;

/// The walk of the source files under a folder: every file that Git does not ignore, tracked
/// or not, and never `.git` or `node_modules`.
fn walk(folder: &Path) -> WalkBuilder {
    let mut walk = WalkBuilder::new(folder);
    walk.hidden(false)
        .ignore(false)
        .git_global(false)
        .git_ignore(true)
        .git_exclude(true)
        .require_git(false)
        .parents(true)
        .follow_links(false)
        .filter_entry(|entry| !matches!(entry.file_name().to_str(), Some(".git" | "node_modules")));
    walk
}

/// The threads that walk one workspace. Reading its folders gains nothing from more.
const WALKERS: usize = 8;

/// Every entry of the walk under a folder, in the order of their paths, then what the walk could
/// not enter. Several threads read the folders, so the order in which they end is not kept.
pub(super) fn walked(folder: &Path) -> Vec<Entry> {
    let found = Mutex::new(Vec::new());
    walk(folder).threads(WALKERS).build_parallel().run(|| {
        Box::new(|entry| {
            found
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(entry);
            WalkState::Continue
        })
    });
    let mut entries = found.into_inner().unwrap_or_else(PoisonError::into_inner);
    entries.sort_by(|left, right| match (left, right) {
        (Ok(left), Ok(right)) => left.path().as_os_str().cmp(right.path().as_os_str()),
        (Err(left), Err(right)) => left.to_string().cmp(&right.to_string()),
        (left, right) => left.is_err().cmp(&right.is_err()),
    });
    entries
}

pub(crate) type Formats = (BTreeMap<WorkspacePath, Format>, Vec<Gap>);
pub(crate) type Entry = Result<ignore::DirEntry, ignore::Error>;

pub(crate) fn format_sources(root: &Path) -> Result<Formats, Refusal> {
    let mut formats = Formats::default();
    for entry in entries(root) {
        record_format(root, &entry, &mut formats, Format::of)?;
    }
    Ok(formats)
}

/// The files that may use a style name: the format files and the code and component files that are
/// read only for their class and id names.
pub(crate) fn style_sources(root: &Path) -> Result<Formats, Refusal> {
    let mut formats = Formats::default();
    for entry in entries(root) {
        record_format(root, &entry, &mut formats, style_format)?;
    }
    Ok(formats)
}

fn style_format(path: &Path) -> Option<Format> {
    Format::of(path).or_else(|| Format::markup_of(path))
}

fn record_format(
    root: &Path,
    entry: &Entry,
    (paths, gaps): &mut Formats,
    select: fn(&Path) -> Option<Format>,
) -> Result<(), Refusal> {
    match entry {
        Ok(entry) => {
            if let Some(format) = select(entry.path())
                && entry.file_type().is_some_and(|kind| !kind.is_dir())
            {
                paths.insert(named(root, entry.path())?, format);
            }
        }
        Err(error) => gaps.push(walk_gap(root, error, |path| select(path).is_some())?),
    }
    Ok(())
}

type SourceTexts<L> = BTreeMap<WorkspacePath, (L, String)>;
pub(crate) type Sources = SourceTexts<Language>;

pub(crate) fn sources<'scope>(
    root: &Path,
    scope: impl Into<Option<&'scope WorkspacePath>>,
) -> Result<(Sources, Vec<Gap>), Refusal> {
    source_texts(root, scope.into(), Language::of, None)
}

pub(crate) fn outline_sources(root: &Path, scope: &WorkspacePath) -> Result<(SourceTexts<LanguageName>, Vec<Gap>), Refusal> {
    source_texts(root, Some(scope), crate::syntax::language::of, None)
}

/// Discover source files and any requested format files in one walk. Keep
/// read failures in walk order regardless of which reader finishes first.
pub(crate) fn source_texts<L: Send>(
    root: &Path,
    scope: Option<&WorkspacePath>,
    language_of: impl Fn(&Path) -> Option<L>,
    formats: Option<&mut Formats>,
) -> Result<(SourceTexts<L>, Vec<Gap>), Refusal> {
    let start = start_of(root, scope)?;
    let inputs = selected(root, &entries(&start), language_of, formats)?;
    Ok(read_sources(inputs, |file| text(root, file)))
}

pub(super) fn selected<L>(
    root: &Path,
    entries: &[Entry],
    language_of: impl Fn(&Path) -> Option<L>,
    mut formats: Option<&mut Formats>,
) -> Result<Vec<Input<L>>, Refusal> {
    let mut inputs = Vec::new();
    for entry in entries {
        if let Some(ref mut inventory) = formats {
            record_format(root, entry, inventory, Format::of)?;
        }
        match entry {
            Ok(entry) => source_entry(root, entry, &language_of, &mut inputs)?,
            Err(error) => inputs.push(Err(walk_gap(root, error, |path| {
                language_of(path).is_some()
            })?)),
        }
    }
    Ok(inputs)
}

type Input<L> = Result<(WorkspacePath, L), Gap>;

// The walk does not follow links. Preserve the target kind for aliases and
// keep broken links as nonregular entries so matching files report a gap.
fn target_kind(entry: &ignore::DirEntry) -> Option<std::fs::FileType> {
    if entry.path_is_symlink() {
        return entry.path().metadata().ok().map(|meta| meta.file_type());
    }
    entry.file_type()
}

fn source_entry<L>(
    root: &Path,
    entry: &ignore::DirEntry,
    language_of: impl FnOnce(&Path) -> Option<L>,
    inputs: &mut Vec<Input<L>>,
) -> Result<(), Refusal> {
    let path = entry.path();
    if let Some(language) = language_of(path) {
        inputs.extend(source_input(root, entry, Some(language))?);
    } else if let Some(language) = unread_language(path)
        && !target_kind(entry).is_some_and(|kind| kind.is_dir())
    {
        inputs.push(Err(Gap::UnreadLanguage {
            file: named(root, path)?,
            language: language.to_owned(),
        }));
    }
    Ok(())
}

/// The input that an entry is when its path was selected: a folder is none, and a file that is not
/// regular, such as a FIFO, is refused before any read, which would wait for a writer.
fn source_input<L>(root: &Path, entry: &ignore::DirEntry, selected: Option<L>) -> Result<Option<Input<L>>, Refusal> {
    let kind = target_kind(entry);
    let Some(language) = selected.filter(|_| !kind.is_some_and(|kind| kind.is_dir())) else {
        return Ok(None);
    };
    let file = named(root, entry.path())?;
    Ok(Some(if kind.is_some_and(|kind| kind.is_file()) {
        Ok((file, language))
    } else {
        Err(Gap::UnreadableFile { file, reason: NOT_REGULAR.to_owned() })
    }))
}

pub(super) fn read_sources<L: Send>(
    inputs: Vec<Input<L>>,
    load: impl Fn(&WorkspacePath) -> Result<String, String> + Sync,
) -> (SourceTexts<L>, Vec<Gap>) {
    use rayon::prelude::*;

    let read = |input: Input<L>| {
        let (file, language) = input?;
        match load(&file) {
            Ok(text) => Ok((file, (language, text))),
            Err(reason) => Err(Gap::UnreadableFile { file, reason }),
        }
    };
    let rows = if inputs.len() < super::text::PARALLEL_FROM {
        inputs.into_iter().map(read).collect::<Vec<_>>()
    } else {
        inputs
            .into_par_iter()
            .with_min_len(super::text::PARALLEL_FROM)
            .map(read)
            .collect()
    };
    let (mut files, mut gaps) = (BTreeMap::new(), Vec::new());
    for row in rows {
        match row {
            Ok((file, source)) => {
                files.insert(file, source);
            }
            Err(gap) => gaps.push(gap),
        }
    }
    (files, gaps)
}

/// The path of a file as an answer names it.
pub(super) fn named(root: &Path, path: &Path) -> Result<WorkspacePath, Refusal> {
    path.strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .and_then(|relative| WorkspacePath::parse(relative).ok())
        .ok_or_else(|| Refusal::WorkspaceNotRead {
            reason: format!(
                "{} has a name that an answer cannot hold",
                path.to_string_lossy()
            ),
        })
}

/// The text of each file of `scope` (the whole workspace when none) that `select` accepts, and a
/// gap for each accepted file that is not a regular file or cannot be read, and for each folder the
/// walk could not enter. The walk, the naming and the reading are those of `sources`; only the
/// choice of files differs, so `match` can read the files of a language that the other questions
/// do not read.
pub(crate) fn texts_of(
    root: &Path,
    scope: Option<&WorkspacePath>,
    select: impl Fn(&Path) -> bool,
) -> Result<(BTreeMap<WorkspacePath, String>, Vec<Gap>), Refusal> {
    let start = start_of(root, scope)?;
    let mut inputs: Vec<Input<()>> = Vec::new();
    for entry in entries(&start) {
        match entry {
            Ok(entry) => {
                let selected = select(entry.path()).then_some(());
                inputs.extend(source_input(root, &entry, selected)?);
            }
            Err(error) => inputs.push(Err(walk_gap(root, &error, &select)?)),
        }
    }
    let (texts, gaps) = read_sources(inputs, |file| text(root, file));
    let texts = texts.into_iter().map(|(file, ((), text))| (file, text));
    Ok((texts.collect(), gaps))
}

/// Where a walk of the workspace starts: the whole workspace, or the scope inside it. A scope that
/// does not exist is refused, so that a missing file is never an empty answer.
pub(super) fn start_of(root: &Path, scope: Option<&WorkspacePath>) -> Result<PathBuf, Refusal> {
    let start = scope.map_or_else(|| root.to_path_buf(), |scope| root.join(scope.as_str()));
    if start.exists() {
        return Ok(start);
    }
    Err(scope.map_or_else(
        || Refusal::WorkspaceNotRead { reason: "the workspace no longer exists".to_owned() },
        |scope| Refusal::TargetFileNotRead { file: scope.clone(), reason: "no file or folder has this path".to_owned() },
    ))
}
