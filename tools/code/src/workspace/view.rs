//! The inputs of one question. A retained digest never substitutes for the
//! independent observation that closes the question.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use code_contract::{Refusal, WorkspacePath};
use rayon::prelude::*;

use super::{Digests, capture, entries, snapshot, snapshot_name, text, walk};
use crate::provider::Language;
use crate::question::{Ending, combine};

pub(crate) type Stop<'a> = &'a dyn Fn() -> bool;
pub(crate) type Scope<'a> = Option<&'a WorkspacePath>;
type Read = Arc<OnceLock<Result<Arc<Source>, String>>>;

pub(crate) struct Source {
    pub(crate) text: Arc<str>,
    pub(crate) digest: blake3::Hash,
    pub(super) kept: crate::syntax::Kept,
}

impl Source {
    pub(super) fn new(text: String) -> Self {
        Self { digest: blake3::hash(text.as_bytes()), text: text.into(), kept: crate::syntax::Kept::default() }
    }
}

pub(crate) struct Inventory {
    pub(crate) entries: Vec<walk::Entry>,
}

#[derive(Default)]
pub(crate) struct Inputs {
    pub(crate) read: Digests,
    pub(crate) absent: BTreeSet<WorkspacePath>,
}

impl From<Digests> for Inputs {
    fn from(read: Digests) -> Self {
        Self { read, ..Self::default() }
    }
}

pub(crate) struct Seen {
    pub(crate) snapshot: String,
    /// The whole workspace, unless it changed during the question.
    pub(crate) basis: Option<Digests>,
}

/// The names that a question looked for, and the files that it looked in.
struct Search {
    language: Language,
    names: BTreeSet<String>,
    files: Digests,
}

impl Search {
    /// The first of the changed files that spells one of the names, as a view has them.
    fn first_in(
        &self,
        view: &View,
        files: &[walk::Entry],
        changed: &BTreeSet<WorkspacePath>,
    ) -> Result<Option<WorkspacePath>, Refusal> {
        let corpus = super::Corpus::from_entries(view, self.language, files)?;
        Ok(corpus.spellings(&self.names)?.first_file(changed))
    }
}

pub(crate) struct View {
    root: PathBuf,
    inventories: Mutex<BTreeMap<PathBuf, Arc<Inventory>>>,
    sources: Mutex<BTreeMap<WorkspacePath, Read>>,
    inputs: Mutex<Inputs>,
    searches: Mutex<Vec<Search>>,
    basis: OnceLock<Option<Digests>>,
}

impl View {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self {
            root,
            inventories: Mutex::default(),
            sources: Mutex::default(),
            inputs: Mutex::default(),
            searches: Mutex::default(),
            basis: OnceLock::new(),
        }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn files(&self, scope: Scope<'_>, stop: Stop<'_>) -> Result<Arc<Inventory>, Ending> {
        Ending::check_stop(stop)?;
        let folder = walk::start_of(&self.root, scope)?;
        let held = Arc::clone(
            self.inventories
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(folder)
                .or_insert_with_key(|path| Arc::new(Inventory { entries: entries(path) })),
        );
        Ending::check_stop(stop)?;
        Ok(held)
    }

    pub(crate) fn source(&self, file: &WorkspacePath, stop: Stop<'_>) -> Result<Arc<Source>, Ending> {
        Ending::check_stop(stop)?;
        self.read(file)
            .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason }.into())
    }

    /// Every TypeScript and JavaScript file of the workspace that could be read, in the order of path.
    pub(crate) fn typescript(&self, stop: Stop<'_>) -> Result<Vec<(WorkspacePath, Arc<Source>)>, Ending> {
        let inventory = self.files(None, stop)?;
        let of_typescript = |path: &Path| Language::of(path).filter(|language| *language == Language::TypeScript);
        let inputs = walk::selected(&self.root, &inventory.entries, of_typescript, None)?;
        let mut files: Vec<_> = inputs
            .into_par_iter()
            .filter_map(|input| {
                let (file, _) = input.ok()?;
                let source = self.read(&file).ok()?;
                Some((file, source))
            })
            .collect();
        Ending::check_stop(stop)?;
        files.sort_by(|(one, _), (other, _)| one.cmp(other));
        Ok(files)
    }

    pub(super) fn read(&self, file: &WorkspacePath) -> Result<Arc<Source>, String> {
        let cell = Arc::clone(
            self.sources
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(file.clone())
                .or_default(),
        );
        cell.get_or_init(|| text(&self.root, file).map(Source::new).map(Arc::new))
            .clone()
    }

    pub(crate) fn sources(
        &self,
        scope: Scope<'_>,
        stop: Stop<'_>,
    ) -> Result<(super::Sources, Vec<code_contract::Gap>), Ending> {
        let inventory = self.files(scope, stop)?;
        let inputs = walk::selected(&self.root, &inventory.entries, Language::of, None)?;
        let result = walk::read_sources(inputs, |file| {
            self.read(file).map(|source| source.text.to_string())
        });
        Ending::check_stop(stop)?;
        Ok(result)
    }

    pub(crate) fn spelling(
        &self,
        lang: Language,
        names: &BTreeSet<String>,
        stop: Stop<'_>,
    ) -> Result<super::corpus::Hits, Ending> {
        let inventory = self.files(None, stop)?;
        let corpus = super::Corpus::from_entries(self, lang, &inventory.entries)?;
        Ending::check_stop(stop)?;
        let mut hits = corpus.spellings(names)?;
        hits.check_projects(self, lang, stop)?;
        Ending::check_stop(stop)?;
        Ok(hits)
    }

    pub(crate) fn observe(&self, inputs: Inputs) -> Result<(), Ending> {
        let mut known = self.inputs.lock().unwrap_or_else(PoisonError::into_inner);
        known.absent.extend(inputs.absent);
        combine(&mut known.read, inputs.read)?;
        if let Some(file) = known
            .absent
            .iter()
            .find(|file| known.read.contains_key(*file))
        {
            return Err(Refusal::SnapshotChanged { file: file.clone() }.into());
        }
        drop(known);
        Ok(())
    }

    /// Says that the question is about names. A file that others add, edit or remove meanwhile then
    /// concerns it only when the file spells one of them.
    pub(crate) fn searched(&self, language: Language, names: BTreeSet<String>, files: Digests) {
        self.searches
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Search { language, names, files });
    }

    /// Only consumers that need a complete workspace basis pay for it.
    pub(crate) fn capture(&self, stop: Stop<'_>) -> Result<Option<&Digests>, Ending> {
        let inventory = self.files(None, stop)?;
        let basis = self
            .basis
            .get_or_init(|| capture::from_entries(&self.root, &inventory.entries, stop));
        Ending::check_stop(stop)?;
        Ok(basis.as_ref())
    }

    fn take_inputs(&mut self, stop: Stop<'_>) -> Result<Digests, Ending> {
        Ending::check_stop(stop)?;
        let Inputs { read, absent } = std::mem::take(held(&mut self.inputs));
        verify_absent(&self.root, &absent)?;
        Ok(read)
    }

    /// On the final attempt only, distinguish changes to the declarations in
    /// scope from changes that may have added or removed an outside use.
    pub(crate) fn close_scope(
        mut self,
        scope: &WorkspacePath,
        stop: Stop<'_>,
    ) -> Result<(String, BTreeSet<WorkspacePath>), Ending> {
        let read = self.take_inputs(stop)?;
        let mut changes = self.changed(stop)?;
        changes.extend(edited(&self.root, &read).cloned());
        Ending::check_stop(stop)?;
        if let Some(file) = changes
            .iter()
            .find(|file| Path::new(file.as_str()).starts_with(scope.as_str()))
        {
            return Err(Refusal::SnapshotChanged { file: file.clone() }.into());
        }
        Ok((snapshot_name(&read), changes))
    }

    /// Checks that what the question read is still so. A change of a file that it only searched
    /// ends it when the file spells a name that it looked for, before the change or after.
    pub(crate) fn close(mut self, stop: Stop<'_>) -> Result<Seen, Ending> {
        let mut read = self.take_inputs(stop)?;
        verify_reads(&self.root, &read)?;
        for search in held(&mut self.searches) {
            combine(&mut read, std::mem::take(&mut search.files))?;
        }
        let snapshot = snapshot_name(&read);
        let changed = self.changed(stop)?;
        if let Some(file) = self.concerned(&changed)? {
            return Err(Refusal::SnapshotChanged { file }.into());
        }
        Ending::check_stop(stop)?;
        let basis = self.basis.into_inner().flatten();
        Ok(Seen { snapshot, basis: basis.filter(|_| changed.is_empty()) })
    }

    /// The files that others added, edited or removed since the question first saw them.
    fn changed(&mut self, stop: Stop<'_>) -> Result<BTreeSet<WorkspacePath>, Ending> {
        let mut changed = edited_sources(&self.root, held(&mut self.sources));
        let mut now = Vec::new();
        for (folder, inventory) in held(&mut self.inventories) {
            let current = entries(folder);
            changed.extend(inventory.moved(&self.root, &current)?);
            if *folder == self.root {
                now = current;
            }
        }
        if let Some(before) = self.basis.get().and_then(Option::as_ref) {
            let after = capture::from_entries(&self.root, &now, stop);
            Ending::check_stop(stop)?;
            let after = after.ok_or_else(|| Refusal::WorkspaceNotRead {
                reason: "the closing workspace inventory could not be read".to_owned(),
            })?;
            changed.extend(differences(before, &after).cloned());
        }
        Ok(changed)
    }

    /// The first changed file that matters to the question. Without a search, each of them does.
    fn concerned(&mut self, changed: &BTreeSet<WorkspacePath>) -> Result<Option<WorkspacePath>, Refusal> {
        let searches = std::mem::take(held(&mut self.searches));
        if changed.is_empty() || searches.is_empty() {
            return Ok(changed.first().cloned());
        }
        let after = Self::new(self.root.clone());
        let views = [
            (&*self, self.listed(changed)),
            (&after, after.listed(changed)),
        ];
        searches
            .iter()
            .flat_map(|search| {
                views
                    .iter()
                    .map(|(view, files)| search.first_in(view, files, changed))
            })
            .find_map(Result::transpose)
            .transpose()
    }

    /// The entries of some files, as this view lists the workspace.
    fn listed(&self, files: &BTreeSet<WorkspacePath>) -> Vec<walk::Entry> {
        let inventory = self.files(None, &|| false);
        let is_one = |entry: &&walk::Entry| {
            let path = entry.as_ref().map(ignore::DirEntry::path);
            path.is_ok_and(|path| walk::named(&self.root, path).is_ok_and(|file| files.contains(&file)))
        };
        inventory.map_or_else(
            |_| Vec::new(),
            |held| held.entries.iter().filter(is_one).cloned().collect(),
        )
    }
}

fn held<T>(field: &mut Mutex<T>) -> &mut T {
    field.get_mut().unwrap_or_else(PoisonError::into_inner)
}

fn edited_sources(root: &Path, sources: &BTreeMap<WorkspacePath, Read>) -> BTreeSet<WorkspacePath> {
    let read: Digests = sources
        .iter()
        .filter_map(|(file, cell)| Some((file.clone(), cell.get()?.as_ref().ok()?.digest)))
        .collect();
    let failed = sources
        .iter()
        .filter(|(file, cell)| matches!(cell.get(), Some(Err(_))) && text(root, file).is_ok())
        .map(|(file, _)| file.clone());
    edited(root, &read).cloned().chain(failed).collect()
}

/// The files whose bytes are other than the ones that were read.
fn edited<'d>(root: &Path, read: &'d Digests) -> impl Iterator<Item = &'d WorkspacePath> {
    let files: Vec<_> = read.keys().collect();
    let now = snapshot(root, &files);
    files
        .into_iter()
        .filter(move |file| now.get(*file) != read.get(*file))
}

fn verify_absent(root: &Path, files: &BTreeSet<WorkspacePath>) -> Result<(), Ending> {
    for file in files {
        if super::missing_file(root, file) != Ok(true) {
            return Err(Refusal::SnapshotChanged { file: file.clone() }.into());
        }
    }
    Ok(())
}

/// Check the files that were actually read. A failed read counts as a change.
pub(crate) fn verify_reads(root: &Path, read: &Digests) -> Result<(), Refusal> {
    match edited(root, read).next() {
        Some(file) => Err(Refusal::SnapshotChanged { file: file.clone() }),
        None => Ok(()),
    }
}

/// Visit changed and removed paths first, then additions. The first path is
/// visible to callers when several files changed during one question.
pub(crate) fn differences<'a, T: PartialEq>(
    before: &'a BTreeMap<WorkspacePath, T>,
    after: &'a BTreeMap<WorkspacePath, T>,
) -> impl Iterator<Item = &'a WorkspacePath> {
    before
        .iter()
        .filter_map(move |(file, value)| (after.get(file) != Some(value)).then_some(file))
        .chain(after.keys().filter(move |file| !before.contains_key(*file)))
}

pub(crate) fn require_same(before: &Digests, after: &Digests) -> Result<(), Refusal> {
    match differences(before, after).next() {
        Some(file) => Err(Refusal::SnapshotChanged { file: file.clone() }),
        None => Ok(()),
    }
}

impl Inventory {
    /// The files that one of the two listings has and the other has not.
    fn moved(&self, root: &Path, current: &[walk::Entry]) -> Result<Vec<WorkspacePath>, Refusal> {
        // Both listings are sorted, with walk errors last. Only a changed listing needs sets.
        if self
            .entries
            .iter()
            .map(entry_key)
            .eq(current.iter().map(entry_key))
        {
            return Ok(Vec::new());
        }
        let paths = |entry: &walk::Entry| entry.as_ref().ok().map(|e| e.path().to_path_buf());
        let old: BTreeSet<_> = self.entries.iter().filter_map(paths).collect();
        let new: BTreeSet<_> = current.iter().filter_map(paths).collect();
        let moved: Vec<_> = old
            .symmetric_difference(&new)
            .map(|path| walk::named(root, path))
            .collect::<Result<_, _>>()?;
        if moved.is_empty() {
            return Err(Refusal::WorkspaceNotRead { reason: "the walk changed during the question".to_owned() });
        }
        Ok(moved)
    }
}

fn entry_key(entry: &walk::Entry) -> Result<(&Path, Option<std::fs::FileType>), String> {
    entry
        .as_ref()
        .map(|entry| (entry.path(), entry.file_type()))
        .map_err(ToString::to_string)
}

#[cfg(test)]
#[path = "../../tests/process/internal/view.rs"]
mod process;
