//! The format files that one question has read, with their digests and the gaps of the reading.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use code_contract::{FileTarget, Gap, Refusal, WorkspacePath};
use rayon::prelude::*;

use crate::format_queries::{document_gaps, parse_gap};
use crate::shown::Text;
use crate::syntax::formats::{Document, Format, Link, ParseFailure};
use crate::{Ending, workspace};

use super::domain::Domain;
use super::matching::names;
use super::resolve::linked_document;

pub(super) struct Catalog<'a> {
    pub(super) root: &'a Path,
    pub(super) ready: BTreeMap<WorkspacePath, File>,
    pub(super) read: BTreeMap<WorkspacePath, blake3::Hash>,
    pub(super) inventory: Option<BTreeMap<WorkspacePath, Format>>,
    pub(super) gaps: Vec<Gap>,
    pub(super) population: u32,
    /// Whether the inventory holds the code and component files that use style names.
    markup: bool,
    /// The spelling of the target: a region that the reader left unread is a gap only if it
    /// spells this.
    pub(super) wanted: Option<String>,
    /// The Tailwind scan of each entry stylesheet, for each token asked about, taken once.
    pub(super) scans: Scans,
    /// The theme tokens that the question judges, which one Tailwind scan is asked about together.
    pub(super) tokens: Vec<String>,
}

/// Scans by entry stylesheet and token.
pub(super) type Scans =
    std::cell::RefCell<BTreeMap<(WorkspacePath, Vec<String>), std::rc::Rc<crate::provider::tailwind::Scan>>>;

pub(super) struct File {
    pub(super) source: String,
    pub(super) document: Arc<Document>,
}

/// How many files are parsed between two looks at whether the caller stopped the question.
const FILES_AT_ONCE: usize = 256;

/// One file as it was read, with its document or why it does not parse.
struct Read {
    source: String,
    digest: blake3::Hash,
    document: Result<Arc<Document>, ParseFailure>,
}

impl Read {
    fn of(root: &Path, file: &WorkspacePath, format: Format) -> Result<Self, String> {
        let source = workspace::text(root, file)?;
        let digest = blake3::hash(source.as_bytes());
        let document = format.kept(&source, workspace::sql_dialect(root, file, format));
        Ok(Self { source, digest, document })
    }
}

impl<'a> Catalog<'a> {
    pub(super) const fn new(root: &'a Path) -> Self {
        Self {
            root,
            ready: BTreeMap::new(),
            read: BTreeMap::new(),
            inventory: None,
            gaps: Vec::new(),
            population: 0,
            markup: false,
            wanted: None,
            scans: std::cell::RefCell::new(BTreeMap::new()),
            tokens: Vec::new(),
        }
    }

    pub(super) fn read_domains(
        &mut self,
        domains: &[Domain],
        selected: Option<&WorkspacePath>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        if domains.is_empty() {
            return Ok(());
        }
        self.markup = domains.iter().any(|domain| domain.reads_markup());
        let (paths, gaps) = self.sources()?;
        if gaps.is_empty() {
            self.inventory = Some(paths.clone());
        }
        self.gaps.extend(gaps);
        self.read_paths(
            paths.into_iter().filter(|(file, format)| {
                selected.is_none_or(|selected| file != selected) && domains.iter().any(|domain| domain.accepts(*format))
            }),
            stop,
        )
    }

    pub(super) fn read_outgoing(
        &mut self,
        selected: &WorkspacePath,
        within: Option<&[Range<usize>]>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        let Some(source) = self.file(selected) else {
            return Ok(());
        };
        let domains = [Domain::Css, Domain::Sql]
            .into_iter()
            .filter(|domain| {
                source
                    .links(within)
                    .any(|link| domain.contains(&link.target))
            })
            .collect::<Vec<_>>();
        let documents = source
            .links(within)
            .filter_map(|link| linked_document(selected, link))
            .collect::<BTreeSet<_>>();
        self.read_domains(&domains, Some(selected), stop)?;
        self.read_paths(
            documents.into_iter().filter_map(|file| {
                let format = Format::of(Path::new(file.as_str()))?;
                (&file != selected).then_some((file, format))
            }),
            stop,
        )
    }

    fn read_paths(
        &mut self,
        paths: impl IntoIterator<Item = (WorkspacePath, Format)>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        let paths: Vec<_> = paths
            .into_iter()
            .filter(|(file, _)| !self.read.contains_key(file))
            .collect();
        for paths in paths.chunks(FILES_AT_ONCE) {
            Ending::check_stop(stop)?;
            let root = self.root;
            let read: Vec<_> = paths
                .par_iter()
                .map(|(file, format)| Read::of(root, file, *format))
                .collect();
            for ((file, format), read) in paths.iter().zip(read) {
                self.take(file, *format, read);
                self.note_gaps(file);
            }
        }
        Ok(())
    }

    fn sources(&self) -> Result<workspace::Formats, Refusal> {
        if self.markup {
            workspace::style_sources(self.root)
        } else {
            workspace::format_sources(self.root)
        }
    }

    /// Reads a file without naming the regions of it that Code Belt does not read: `note_gaps` does.
    pub(super) fn parse_file(&mut self, file: &WorkspacePath, format: Format) {
        self.take(file, format, Read::of(self.root, file, format));
    }

    fn take(&mut self, file: &WorkspacePath, format: Format, read: Result<Read, String>) {
        self.population = self.population.saturating_add(1);
        let Read { source, digest, document } = match read {
            Ok(read) => read,
            Err(reason) => {
                self.gaps
                    .push(Gap::UnreadableFile { file: file.clone(), reason });
                return;
            }
        };
        self.read.insert(file.clone(), digest);
        match document {
            Ok(document) => {
                self.ready.insert(file.clone(), File { source, document });
            }
            // A file that Code Belt cannot parse holds a link to what the question is about only if
            // its text spells the name that every such link spells.
            Err(error) => {
                let wanted = self.wanted.as_deref().unwrap_or_default();
                let spelled = crate::format_queries::spells(&source, wanted);
                self.gaps
                    .extend(spelled.then(|| parse_gap(format, file, error)));
            }
        }
    }

    /// The gaps of the regions that Code Belt left unread in a file it has read, among them only those
    /// that spell what the question is about, once it is known.
    pub(super) fn note_gaps(&mut self, file: &WorkspacePath) {
        if let Some(held) = self.ready.get(file) {
            self.gaps.extend(document_gaps(
                &Text::new(file, &held.source),
                &held.document,
                self.wanted.as_deref(),
            ));
        }
    }

    pub(super) fn file(&self, path: &WorkspacePath) -> Option<&File> {
        self.ready.get(path)
    }

    pub(super) fn snapshot(&self) -> Result<String, Refusal> {
        workspace::view::verify_reads(self.root, &self.read)?;
        self.check_inventory()?;
        let snapshot = workspace::snapshot_name(&self.read);
        let missing = self
            .gaps
            .iter()
            .filter_map(|gap| match gap {
                Gap::NoVerdict { missing_target: Some(target), .. } => Some(target.as_ref()),
                _ => None,
            })
            .filter_map(|target| match target {
                FileTarget::File { file } => Some(file),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        if missing.is_empty() {
            return Ok(snapshot);
        }
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"code.format.missing-files/1\0");
        hasher.update(snapshot.as_bytes());
        if let Some(file) = missing
            .iter()
            .find(|file| workspace::missing_file(self.root, file) != Ok(true))
        {
            return Err(Refusal::SnapshotChanged { file: (*file).clone() });
        }
        for file in missing {
            hasher.update(file.as_str().as_bytes());
            hasher.update(&[0]);
        }
        Ok(hasher.finalize().to_hex().to_string())
    }

    fn check_inventory(&self) -> Result<(), Refusal> {
        let Some(inventory) = &self.inventory else {
            return Ok(());
        };
        let (current, gaps) = self.sources()?;
        if &current == inventory && gaps.is_empty() {
            return Ok(());
        }
        let file = workspace::view::differences(inventory, &current)
            .next()
            .or_else(|| self.read.keys().next())
            .ok_or_else(|| Refusal::WorkspaceNotRead {
                reason: "the format inventory changed before its files were read".to_owned(),
            })?;
        Err(Refusal::SnapshotChanged { file: file.clone() })
    }
}

impl File {
    pub(super) fn links<'a>(&'a self, within: Option<&'a [Range<usize>]>) -> impl Iterator<Item = &'a Link> {
        self.document
            .links
            .iter()
            .filter(move |link| within.is_none_or(|within| within.iter().any(|range| range.contains(&link.at.start))))
    }

    pub(super) fn links_named<'a>(
        &'a self,
        path: &'a WorkspacePath,
        domain: Domain,
        target: &'a FileTarget,
    ) -> impl Iterator<Item = &'a Link> {
        self.document
            .links
            .iter()
            .filter(move |link| domain.contains(&link.target) && names(path, &link.target, target))
    }
}
