//! The source files of the workspace for one language, read once, and the scan of them for a name.
//!
//! A question about one declaration needs the files that hold its name. A question about every
//! declaration of a scope asks that for each name, so the walk and the reads happen once and each
//! name is then found in memory. The digest of a file is that of the bytes read here, so a file
//! that changes later is seen by the second snapshot.

mod read;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use code_contract::{Gap, Refusal, WorkspacePath};
use rayon::prelude::*;

use super::view::{Source, View};
use crate::provider::Language;
use crate::syntax;
use std::sync::Arc;

use super::line::continues_a_word as is_identifier;
use super::link::{holds_code, markup_template, unread_gap};
use super::scan::{Candidate, Scan};
use super::walk::named;

/// The files of one language that the workspace holds, as they were read once.
pub(crate) struct Corpus {
    root: PathBuf,
    held: Vec<Held>,
    /// What the walk could not examine, whatever the name.
    gaps: Vec<Gap>,
}

struct Held {
    at: PathBuf,
    source: Arc<Source>,
    kind: Kind,
}

enum Kind {
    /// A source file. It may re-export a name that it does not spell through `export *`.
    Source { exports_all: bool },
    /// A file of a language that no provider reads. Its code may refer to a name, and Code Belt cannot
    /// examine that code, so a file that holds the name is a gap.
    Unread { digest: blake3::Hash },
}

/// What one file is to the scan for a name.
enum Found {
    Nothing,
    Candidate(WorkspacePath, Candidate),
    Gap(Gap),
}

impl Corpus {
    /// Inferred TypeScript projects only see open files. A consumer may spell
    /// only a forwarded name. Discover those files before the first request.
    pub(super) fn include_callers(&self, target: &str, scan: &mut Scan) -> Result<(), Refusal> {
        let mut seen = BTreeSet::new();
        let mut pending = BTreeSet::from([target.to_owned()]);
        while let Some(name) = pending.pop_first() {
            if !seen.insert(name.clone()) {
                continue;
            }
            for held in &self.held {
                held.include_calls(&self.root, &name, &mut pending, scan)?;
            }
        }
        scan.names.append(&mut seen);
        Ok(())
    }

    /// Reads the workspace. It refuses when the workspace itself cannot be walked; everything
    /// smaller that it could not examine is a gap.
    pub(crate) fn read(root: &Path, language: Language) -> Result<Self, Refusal> {
        let view = View::new(root.to_path_buf());
        Self::from_entries(&view, language, &super::entries(root))
    }

    pub(crate) fn from_entries(view: &View, language: Language, entries: &[super::walk::Entry]) -> Result<Self, Refusal> {
        let root = view.root();
        let (mut held, gaps) = read::files(view, language, entries)?;
        // The threads of the walk finish in any order; an answer must not depend on it.
        held.sort_by(|a, b| a.at.cmp(&b.at));
        Ok(Self { root: root.to_path_buf(), held, gaps })
    }

    /// Queries in both directions name this same population. An embedding file
    /// can add or remove a gap, even if its spelling was decoded lossily.
    pub(crate) fn source_digests(&self) -> Result<super::Digests, Refusal> {
        self.held
            .iter()
            .map(|held| {
                let digest = match held.kind {
                    Kind::Source { .. } => held.source.digest,
                    Kind::Unread { digest } => digest,
                };
                Ok((named(&self.root, &held.at)?, digest))
            })
            .collect()
    }

    pub(crate) fn into_gaps(self) -> Vec<Gap> {
        self.gaps
    }

    /// Each candidate belongs to its spelling, even if many declarations share it.
    pub(super) fn spellings(self, names: &BTreeSet<String>) -> Result<Hits, Refusal> {
        let (words, other): (HashSet<_>, HashSet<_>) = names
            .iter()
            .map(String::as_str)
            .partition(|name| !name.is_empty() && name.chars().all(is_identifier));
        let mut scans: HashMap<_, _> = words
            .iter()
            .map(|&word| {
                (
                    word.to_owned(),
                    Scan { candidates: BTreeMap::new(), gaps: self.gaps.clone(), names: BTreeSet::new() },
                )
            })
            .collect();
        let rows = self
            .held
            .par_iter()
            .map(|held| held.find_many(&self.root, &words))
            .collect::<Result<Vec<_>, _>>()?;
        for (word, found) in rows.into_iter().flatten() {
            let scan = scans
                .get_mut(word)
                .ok_or_else(|| Refusal::WorkspaceNotRead { reason: "unrequested word in the spelling index".to_owned() })?;
            scan.include(found);
        }
        for name in other {
            scans.insert(name.to_owned(), self.scan(name)?);
        }
        Ok(Hits(
            scans
                .into_iter()
                .map(|(name, scan)| (name, Arc::new(scan)))
                .collect(),
        ))
    }

    /// The same on every processor, for a question about one name.
    pub(super) fn scan(&self, name: &str) -> Result<Scan, Refusal> {
        let found = self
            .held
            .par_iter()
            .map(|held| held.find(&self.root, name))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(self.found(found))
    }

    fn found(&self, found: Vec<Found>) -> Scan {
        let mut scan = Scan { candidates: BTreeMap::new(), gaps: self.gaps.clone(), names: BTreeSet::new() };
        for item in found {
            scan.include(item);
        }
        scan
    }
}

impl Scan {
    fn include(&mut self, item: Found) {
        match item {
            Found::Nothing => {}
            Found::Candidate(file, candidate) => {
                self.candidates.insert(file, candidate);
            }
            Found::Gap(gap) => self.gaps.push(gap),
        }
    }
}

pub(crate) struct Hits(HashMap<String, Arc<Scan>>);

impl Hits {
    pub(super) fn check_projects(
        &mut self,
        view: &View,
        language: Language,
        stop: super::view::Stop<'_>,
    ) -> Result<(), crate::Ending> {
        let files = self
            .0
            .values()
            .flat_map(|scan| scan.candidates.iter())
            .map(|(file, candidate)| (file, candidate.text.as_ref()));
        let imports = crate::graph::AlternateImports::read(view, language, files, stop)?;
        if !imports.different.is_empty() {
            for scan in self.0.values_mut() {
                let scan = Arc::make_mut(scan);
                scan.gaps
                    .extend(scan.candidates.keys().filter_map(|file| imports.gap(file)));
            }
        }
        view.observe(imports.read.into())
    }

    /// The first of the searched files that spells a name, or that may and could not be read.
    pub(super) fn first_file(&self, searched: &BTreeSet<WorkspacePath>) -> Option<WorkspacePath> {
        let scans = || self.0.values();
        scans()
            .flat_map(|scan| scan.candidates.keys())
            .min()
            .or_else(|| {
                searched
                    .first()
                    .filter(|_| scans().any(|scan| !scan.gaps.is_empty()))
            })
            .cloned()
    }

    pub(crate) fn scan(&self, name: &str) -> Result<&Arc<Scan>, Refusal> {
        self.0.get(name).ok_or_else(|| Refusal::WorkspaceNotRead {
            reason: "the declaration was absent from the requested spellings".to_owned(),
        })
    }
}

impl Held {
    fn find_many<'a>(&self, root: &Path, words: &HashSet<&'a str>) -> Result<Vec<(&'a str, Found)>, Refusal> {
        let Kind::Source { exports_all } = self.kind else {
            return self.unread_names(root, words);
        };
        let file = named(root, &self.at)?;
        let text = self.source.text.as_ref();
        let mut occurrences = super::line::selected(text, words);
        if super::text::may_escape(&self.at, text) || exports_all && self.source.kept.exports_all(text, &file) != Some(false) {
            for &name in words {
                occurrences.entry(name).or_default();
            }
        }
        Ok(occurrences
            .into_iter()
            .map(|(name, sites)| (name, self.candidate(file.clone(), name, sites)))
            .collect())
    }

    fn unread_names<'a>(&self, root: &Path, words: &HashSet<&'a str>) -> Result<Vec<(&'a str, Found)>, Refusal> {
        let text = self.source.text.as_ref();
        let shell = syntax::language::of(&self.at) == Some(code_contract::LanguageName::Bash);
        let source = syntax::spelling::code_of(&self.at, text);
        let decoded = (shell && text.contains('\\')).then(|| syntax::spelling::unescaped(text));
        let mut names: HashSet<_> = std::iter::once(source.as_ref())
            .chain(decoded.as_deref())
            .flat_map(|s| s.split(|c| !is_identifier(c) || (shell && c == '$')))
            .filter_map(|name| words.get(name).copied())
            .collect();
        // Shell syntax treats $ as a boundary. It can also be part of the
        // requested script identifier, so leave those names to the shell reader.
        if shell {
            names.extend(words.iter().copied().filter(|name| name.contains('$')));
        }
        names
            .into_iter()
            .map(|name| Ok((name, self.find_unread(root, name)?)))
            .collect()
    }

    fn include_calls(&self, root: &Path, name: &str, pending: &mut BTreeSet<String>, scan: &mut Scan) -> Result<(), Refusal> {
        if !matches!(self.kind, Kind::Source { .. }) {
            return Ok(());
        }
        let Some(file) = self.reached_by(root, name, false)? else {
            return Ok(());
        };
        let Some(sites) = self.source.kept.forwarding(&self.source.text, &file, name) else {
            return Ok(());
        };
        pending.extend(sites.renames.iter().cloned());
        pending.extend(sites.forwards.iter().map(|edge| edge.name.clone()));
        let candidate = scan.candidates.entry(file).or_insert_with(|| Candidate {
            text: Arc::clone(&self.source.text),
            digest: self.source.digest,
            occurrences: Vec::new(),
            bindings: Vec::new(),
            imports: Vec::new(),
            calls: BTreeMap::new(),
        });
        candidate.calls.insert(name.to_owned(), sites.clone());
        Ok(())
    }

    fn find(&self, root: &Path, name: &str) -> Result<Found, Refusal> {
        match self.kind {
            Kind::Source { exports_all } => self.find_source(root, name, exports_all),
            Kind::Unread { .. } => self.find_unread(root, name),
        }
    }

    fn find_source(&self, root: &Path, name: &str, may_export_all: bool) -> Result<Found, Refusal> {
        let Some(file) = self.reached_by(root, name, may_export_all)? else {
            return Ok(Found::Nothing);
        };
        let sites = super::line::occurrences_of(&self.source.text, name);
        if sites.is_empty() && !may_export_all && !super::text::may_escape(&self.at, &self.source.text) {
            return Ok(Found::Nothing);
        }
        Ok(self.candidate(file, name, sites))
    }

    fn candidate(&self, file: WorkspacePath, name: &str, sites: Vec<super::Occurrence>) -> Found {
        let source = &self.source;
        let facts = source
            .kept
            .name_in_file(&source.text, &file, name)
            .and_then(|syntax| super::text::classify(&source.text, sites, syntax));
        let Some((occurrences, syntax)) = facts else {
            return Found::Gap(Gap::UnparsedFile { origin: syntax::origin_for(&file), file });
        };
        candidate_found(
            file,
            Candidate {
                text: Arc::clone(&source.text),
                digest: source.digest,
                occurrences,
                bindings: syntax.bindings,
                imports: syntax.imports,
                calls: BTreeMap::new(),
            },
        )
    }

    /// The file, when it can matter to the name: it spells the name, or it re-exports every name
    /// of a module. The text only says that it might do the second; the parse says whether it does.
    fn reached_by(&self, root: &Path, name: &str, may_export_all: bool) -> Result<Option<WorkspacePath>, Refusal> {
        let spelled = self.source.text.contains(name) || super::text::may_escape(&self.at, &self.source.text);
        if !spelled && !may_export_all {
            return Ok(None);
        }
        let file = named(root, &self.at)?;
        let skipped = !spelled && self.source.kept.exports_all(&self.source.text, &file) == Some(false);
        Ok((!skipped).then_some(file))
    }

    fn find_unread(&self, root: &Path, name: &str) -> Result<Found, Refusal> {
        let matches = if syntax::language::of(&self.at) == Some(code_contract::LanguageName::Bash) {
            syntax::bash::may_name(&self.source.text, name)
        } else {
            word_starts(
                &syntax::spelling::code_of(&self.at, &self.source.text),
                name,
            )
            .next()
            .is_some()
        };
        let templated = markup_template(&self.at).is_none() || holds_code(&self.source.text);
        if !matches || !templated {
            return Ok(Found::Nothing);
        }
        Ok(unread_gap(named(root, &self.at)?).map_or(Found::Nothing, Found::Gap))
    }
}

fn candidate_found(file: WorkspacePath, candidate: Candidate) -> Found {
    if candidate.occurrences.is_empty() && !candidate.imports.iter().any(|import| import.star) {
        Found::Nothing
    } else {
        Found::Candidate(file, candidate)
    }
}

/// Byte offsets where the spelling is not part of a longer identifier.
pub(super) fn word_starts<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(name).filter_map(move |(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        (!before.is_some_and(is_identifier) && !after.is_some_and(is_identifier)).then_some(at)
    })
}
