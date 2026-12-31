//! The scan of the workspace for one name: the candidate files that hold it, and the gaps.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{Gap, Refusal, WorkspacePath};

use crate::provider::Language;
use crate::syntax::rust::scope::{Names, RenamedImports};
use crate::syntax::{Kept, NamedImport, PropertyBinding};

use super::corpus::Corpus;
use super::occurrence::Occurrence;
use super::text::occurrences_with;

/// A file that holds the name, as it was read once.
#[derive(Clone)]
pub(crate) struct Candidate {
    pub text: std::sync::Arc<str>,
    /// The digest of the bytes that were read: the first snapshot of this file.
    pub digest: blake3::Hash,
    pub occurrences: Vec<Occurrence>,
    pub bindings: Vec<PropertyBinding>,
    pub imports: Vec<NamedImport>,
    pub calls: BTreeMap<String, crate::syntax::forwarding::Sites>,
}

impl Candidate {
    pub(crate) fn digests(files: &BTreeMap<WorkspacePath, Self>) -> super::Digests {
        files
            .iter()
            .map(|(file, candidate)| (file.clone(), candidate.digest))
            .collect()
    }

    /// The compiler can name an ignored generated file after the workspace
    /// walk. Close its import chain against the same captured source bytes.
    pub(crate) fn include_named_imports(&mut self, file: &WorkspacePath, name: &str) {
        if Language::of(Path::new(file.as_str())) != Some(Language::Rust) {
            return;
        }
        let aliases = RustAliases::read(&self.text);
        let mut pending = BTreeSet::from([name]);
        let mut seen = BTreeSet::new();
        while let Some(current) = pending.pop_first() {
            if seen.insert(current) {
                aliases.include_block_uses(file, self, current);
                pending.extend(aliases.imports.module_aliases(current));
            }
        }
        for local in seen.into_iter().filter(|local| *local != name) {
            self.occurrences
                .extend(aliases.uses(file, &self.text, local));
        }
        self.order_occurrences();
    }

    fn order_occurrences(&mut self) {
        self.occurrences.sort_unstable_by_key(|at| at.start_byte);
        self.occurrences.dedup_by_key(|at| at.start_byte);
    }

    fn local_function(&self, name: &str) -> bool {
        self.occurrences.iter().any(|at| at.declares)
            && Names::read(&self.text).is_some_and(|names| names.declares_only_local_function(name))
    }
}

#[derive(Clone)]
pub(crate) struct Scan {
    pub candidates: BTreeMap<WorkspacePath, Candidate>,
    pub gaps: Vec<Gap>,
    /// Every spelling that was looked for: the name, and the names that files give it.
    pub names: BTreeSet<String>,
}

#[derive(Default)]
struct RustAliases {
    imports: RenamedImports,
    syntax: Kept,
}

impl RustAliases {
    fn read(text: &str) -> Self {
        let imports = Names::read(text).map_or_else(RenamedImports::default, |names| names.renamed_imports());
        Self { imports, ..Self::default() }
    }

    fn uses(&self, file: &WorkspacePath, text: &str, name: &str) -> impl Iterator<Item = Occurrence> + use<> {
        occurrences_with(text, file, name, |text| {
            self.syntax.name_in_file(text, file, name)
        })
        .into_iter()
        .flat_map(|(occurrences, _)| occurrences)
        .filter(|at| at.is_code)
    }

    fn include_block_uses(&self, file: &WorkspacePath, candidate: &mut Candidate, name: &str) {
        for (local, blocks) in self.imports.block_aliases(name) {
            let uses = self.uses(file, &candidate.text, local).filter(|at| {
                blocks
                    .iter()
                    .any(|&(start, end)| start <= at.start_byte && at.end_byte <= end)
            });
            candidate.occurrences.extend(uses);
        }
    }
}

impl Scan {
    /// Follow renamed imports and re-exports in the same captured corpus. A
    /// different spelling is a candidate for references, never a rename edit.
    pub(crate) fn rust_references(corpus: &Corpus, name: &str) -> Result<Self, Refusal> {
        let mut scan = corpus.scan(name)?;
        let mut files = BTreeMap::new();
        let mut seen = BTreeSet::from([name.to_owned()]);
        let mut pending = scan.include_block_aliases(name, &mut files);
        while let Some(local) = pending.pop_first() {
            if seen.insert(local.clone()) {
                let mut extra = corpus.scan(&local)?;
                pending.extend(extra.include_block_aliases(&local, &mut files));
                scan.include_alias(&local, extra);
            }
        }
        for read in scan.candidates.values_mut() {
            read.order_occurrences();
        }
        scan.names = seen;
        Ok(scan)
    }

    /// Block bindings are consumed in this file. Module bindings can lead to another file.
    fn include_block_aliases(&mut self, name: &str, files: &mut BTreeMap<WorkspacePath, RustAliases>) -> BTreeSet<String> {
        let mut modules = BTreeSet::new();
        for (file, candidate) in self
            .candidates
            .iter_mut()
            .filter(|(_, candidate)| candidate.text.contains("as"))
        {
            let aliases = files
                .entry(file.clone())
                .or_insert_with(|| RustAliases::read(&candidate.text));
            modules.extend(aliases.imports.module_aliases(name).map(str::to_owned));
            aliases.include_block_uses(file, candidate, name);
        }
        modules
    }

    fn include_alias(&mut self, name: &str, mut extra: Self) {
        for (file, mut candidate) in extra.candidates {
            candidate.occurrences.retain(|at| at.is_code);
            if candidate.occurrences.is_empty() || candidate.local_function(name) {
                continue;
            }
            match self.candidates.entry(file) {
                std::collections::btree_map::Entry::Occupied(mut known) => {
                    known.get_mut().occurrences.extend(candidate.occurrences);
                }
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(candidate);
                }
            }
        }
        extra.gaps.retain(|gap| !self.gaps.contains(gap));
        self.gaps.extend(extra.gaps);
    }
}

/// Whether a file with this name is a source file of the language: one that one provider
/// reads, and that a question about a symbol of that language examines.
pub(crate) fn is_source(path: &Path, language: Language) -> bool {
    Language::of(path) == Some(language)
}

/// Reads the workspace for one name, and for the files that spell a second word as a name, in one
/// read. A question about many names reads it once, as a `Corpus`.
pub(crate) fn scan(
    root: &Path,
    name: &str,
    also: Option<&str>,
    language: Language,
) -> Result<(Scan, BTreeMap<WorkspacePath, Candidate>), Refusal> {
    Corpus::read(root, language)?.scan_names(name, also, language)
}

impl Corpus {
    pub(crate) fn scan_names(
        &self,
        name: &str,
        also: Option<&str>,
        language: Language,
    ) -> Result<(Scan, BTreeMap<WorkspacePath, Candidate>), Refusal> {
        let mut scan = self.scan(name)?;
        scan.names
            .extend([Some(name), also].into_iter().flatten().map(str::to_owned));
        if language == Language::TypeScript {
            self.include_callers(name, &mut scan)?;
        }
        let spelling = also.map(|word| self.scan(word)).transpose()?;
        Ok((
            scan,
            spelling.map_or_else(BTreeMap::new, |found| found.candidates),
        ))
    }
}
