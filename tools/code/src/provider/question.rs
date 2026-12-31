//! One question to the provider: the files that it is given, the references and the definitions
//! that it is asked for, and the record of what it said about each occurrence.

use std::collections::{BTreeMap, HashSet};

use code_contract::{Gap, WorkspacePath};

use crate::Phases;
use crate::answer::{Examined, Said};
use crate::workspace::{self, Candidate, Occurrence};

use super::Provider;
use super::failure::{Failure, loading_failure};
use super::listing::Listed;

/// Why a place that a `#[cfg]` leaves out has no verdict, and what a caller can do about it.
const LEFT_OUT: &str = "a `#[cfg]` leaves this code out of the build that rust-analyzer analyses, so it resolves nothing \
here: read these places, or ask again with the `[build] target` that compiles them in `.cargo/config.toml`";

/// Per-conversation facts. Document associations apply only to the current file.
#[derive(Default)]
pub(crate) struct Evidence {
    pub(super) proven: super::witness::Proven,
    pub(super) runnables: Option<(WorkspacePath, super::RunnableEvidence)>,
    pub(super) generated: std::cell::OnceCell<Vec<(std::path::PathBuf, String)>>,
    inactive: BTreeMap<WorkspacePath, Vec<std::ops::Range<usize>>>,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(crate) enum Projection {
    #[default]
    References,
    Consumers,
    Existence,
}

/// One question to the provider.
#[derive(Clone, Copy)]
pub(crate) struct Question<'q> {
    pub target_file: &'q WorkspacePath,
    /// The last part of the name of the target: the word that the occurrences spell.
    pub name: &'q str,
    /// The declarations of the target, in the order of position. Never empty.
    pub declarations: &'q [Occurrence],
    pub candidates: &'q BTreeMap<WorkspacePath, Candidate>,
    pub projection: Projection,
    /// The sources of the workspace, for a question that wants the heirs of a type at any distance.
    pub view: Option<&'q workspace::View>,
    pub stop: &'q dyn Fn() -> bool,
}

/// What the provider said about every occurrence of the name.
pub(crate) struct Record {
    pub(crate) runnables: super::RunnableEvidence,
    pub implementations: Vec<code_contract::Declaration>,
    /// Each examined file with its occurrences: the ones that spell the name, and the ones that
    /// the provider listed under a local name.
    pub examined: BTreeMap<WorkspacePath, Vec<Examined>>,
    /// The files that the provider named and that could not be read.
    pub gaps: Vec<Gap>,
    /// The files that the provider named and that were no candidates, each with the digest of
    /// the bytes that were read. Such a file is one that Git ignores.
    pub named: BTreeMap<WorkspacePath, blake3::Hash>,
}

impl Record {
    /// Takes what `other` says of each file that is `its` to judge, and what the server named there.
    pub(crate) fn take(&mut self, other: Self, its: impl Fn(&WorkspacePath) -> bool) {
        self.examined
            .extend(other.examined.into_iter().filter(|(file, _)| its(file)));
        self.named
            .extend(other.named.into_iter().filter(|(file, _)| its(file)));
        self.implementations.extend(other.implementations);
        self.implementations
            .sort_by(|one, next| one.span.cmp(&next.span));
        self.implementations.dedup();
        self.gaps.extend(other.gaps);
    }
}

impl Evidence {
    fn inactive_regions(
        &mut self,
        provider: &mut Provider,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<&[std::ops::Range<usize>], Failure> {
        use std::collections::btree_map::Entry;
        Ok(match self.inactive.entry(file.clone()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(slot) => slot.insert(provider.inactive_regions(file, text, stop)?),
        })
    }
}

impl Provider {
    /// A loading provider never supplies a verdict, even when it reported quiescence before
    /// a request invalidated its analysis.
    pub(crate) fn ask(
        &mut self,
        question: Question<'_>,
        phases: &mut Phases,
        evidence: &mut Evidence,
    ) -> Result<Record, Failure> {
        if let Some(reason) = self.not_ready() {
            return Ok(not_asked(question.candidates, reason));
        }
        let result = self.ask_ready(question, phases, evidence);
        Ok(self.stable(result)?.unwrap_or_else(|| {
            not_asked(
                question.candidates,
                self.not_ready.as_deref().unwrap_or_default(),
            )
        }))
    }

    /// Converts only transient protocol responses to readiness gaps; permanent failures remain
    /// refusals and cancellation remains cancellation.
    pub(super) fn stable<T>(&mut self, result: Result<T, Failure>) -> Result<Option<T>, Failure> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(failure) => match loading_failure(&failure) {
                Some(reason) => {
                    self.not_ready = Some(reason.to_owned());
                    Ok(None)
                }
                None => Err(failure),
            },
        }
    }

    /// The files that the provider listed and that were no candidates join the candidates. A
    /// file that cannot be read is a gap.
    pub(super) fn join_listed(
        &mut self,
        question: &Question<'_>,
        listed: &Listed,
        joined: &mut BTreeMap<WorkspacePath, Candidate>,
        gaps: &mut Vec<Gap>,
    ) -> Result<(), Failure> {
        for file in listed
            .0
            .keys()
            .filter(|file| !question.candidates.contains_key(*file))
        {
            // A second reference group must not replace the original snapshot.
            if joined.contains_key(file) {
                continue;
            }
            match workspace::read(&self.root, file, question.name) {
                Ok(mut candidate) => {
                    candidate.include_named_imports(file, question.name);
                    self.open(file, &candidate.text, question.stop)?;
                    joined.insert(file.clone(), candidate);
                }
                Err(reason) => gaps.push(Gap::UnreadableFile { file: file.clone(), reason }),
            }
        }
        Ok(())
    }

    /// Confirm imports resolved through an alias, then explain inactive Rust sites.
    fn settle_rust(
        &mut self,
        question: &Question<'_>,
        joined: &BTreeMap<WorkspacePath, Candidate>,
        examined: &mut BTreeMap<WorkspacePath, Vec<Examined>>,
        evidence: &mut Evidence,
    ) -> Result<(), Failure> {
        if !self.serves(super::Language::Rust) {
            return Ok(());
        }
        super::omitted::confirm_rust_aliases(question, examined);
        for (file, candidate) in question.candidates.iter().chain(joined) {
            let mut open = unsettled_in(question, file, examined.get_mut(file));
            if open.is_empty() {
                continue;
            }
            let left_out = evidence.inactive_regions(self, file, &candidate.text, question.stop)?;
            open.retain(|site| {
                left_out
                    .iter()
                    .any(|region| region.contains(&site.occurrence.start_byte))
            });
            for site in open {
                site.said = Said::Failed(LEFT_OUT.to_owned());
            }
        }
        Ok(())
    }

    /// The admitted digest is already known. Rehashing an open document for each
    /// occurrence of a common spelling would make the cost depend on its full length.
    pub(super) fn open_candidate(
        &mut self,
        file: &WorkspacePath,
        candidate: &Candidate,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        if self.opened.get(file) == Some(&candidate.digest) {
            return Ok(());
        }
        self.open(file, &candidate.text, stop)
    }

    /// Opens the candidates that the server needs before it is asked. tsrs reads the files of a project
    /// itself once it has one of them open, and takes 20 ms to be given each: 37 s for the 1,804 files
    /// of VS Code that spell `IDisposable`, which it lists in 7 s. So it gets one file of each project
    /// and each file that no config governs.
    fn open_projects(&mut self, question: &Question<'_>) -> Result<(), Failure> {
        let mut folders = super::governed::Folders::default();
        let mut loaded: HashSet<_> = folders
            .project(&self.root, question.target_file)
            .into_iter()
            .collect();
        for (file, candidate) in question.candidates {
            let is_found = self.can_wait(question, file, candidate)
                && folders
                    .project(&self.root, file)
                    .is_some_and(|project| !loaded.insert(project));
            if !is_found {
                self.open_candidate(file, candidate, question.stop)?;
            }
        }
        Ok(())
    }

    /// Whether tsrs may read `file` from the disk. The target is always opened, and a file that
    /// reaches it only under another name is not found otherwise. One that is open since the last
    /// question costs nothing to take back, and saves a second listing.
    fn can_wait(&self, question: &Question<'_>, file: &WorkspacePath, candidate: &Candidate) -> bool {
        self.serves(super::Language::TypeScript)
            && file != question.target_file
            && !candidate.occurrences.is_empty()
            && !self.carried.contains_key(file)
    }

    /// The references of the target. A place that is not among them is judged by its definition, and
    /// only an open file gives one that can be trusted: for a closed one tsrs names the origin of an
    /// exported alias, as if the alias itself had no use there. So each closed file with such a place
    /// is opened, and the references are listed again.
    fn list_references(&mut self, question: &Question<'_>) -> Result<Listed, Failure> {
        let listed = self.list_target(question)?;
        let closed: Vec<_> = question
            .candidates
            .iter()
            .filter(|(file, candidate)| {
                !self.opened.contains_key(*file)
                    && candidate
                        .occurrences
                        .iter()
                        .any(|at| at.is_code && !listed.holds(file, at))
            })
            .collect();
        if closed.is_empty() {
            return Ok(listed);
        }
        for (file, candidate) in closed {
            self.open_candidate(file, candidate, question.stop)?;
        }
        self.list_target(question)
    }

    fn ask_ready(&mut self, question: Question<'_>, phases: &mut Phases, evidence: &mut Evidence) -> Result<Record, Failure> {
        let (name, candidates, stop) = (question.name, question.candidates, question.stop);
        self.open_projects(&question)?;
        phases.mark("open the candidate files");
        let mut listed = self.list_references(&question)?;
        phases.mark("references");

        self.list_bindings(candidates, &mut listed, stop)?;
        phases.mark("references at destructured bindings");
        let (mut joined, mut gaps) = (BTreeMap::new(), Vec::new());
        self.join_listed(&question, &listed, &mut joined, &mut gaps)?;
        if question.projection == Projection::Existence
            && let Some((file, at)) = listed.first_use(&question)
        {
            let mut runnables = self.runnables_for(&question, evidence)?;
            let witness = Examined { occurrence: at.clone(), alias: None, said: Said::Listed };
            let mut named = std::mem::take(&mut runnables.read);
            named.extend(
                joined
                    .into_iter()
                    .map(|(file, candidate)| (file, candidate.digest)),
            );
            return Ok(Record {
                runnables,
                implementations: Vec::new(),
                examined: BTreeMap::from([(file.clone(), vec![witness])]),
                gaps,
                named,
            });
        }
        self.list_uses_in_build_output(&question, &mut listed, evidence)?;

        let mut examined = self.examine(name, candidates, &joined, &listed, stop)?;
        let followed = self.follow_omitted(&question, &examined, &mut listed)?;
        if followed.grew {
            self.join_listed(&question, &listed, &mut joined, &mut gaps)?;
            examined = self.examine(name, candidates, &joined, &listed, stop)?;
        }
        followed.settle(&question, &mut examined);
        self.settle_rust(&question, &joined, &mut examined, evidence)?;
        if self.serves(super::Language::TypeScript) {
            self.runtime_sources(&question, &mut joined, &mut examined, &mut gaps)?;
            Examined::check_runtime_definitions(question.target_file, &mut examined);
            self.forwarded_calls(&question, &mut examined)?;
            self.typed_handlers(&question, &joined, &mut examined)?;
        }
        phases.mark("definitions");

        let mut named = Candidate::digests(&joined);
        let mut runnables = self.runnables_for(&question, evidence)?;
        named.append(&mut runnables.read);
        let heirs = self.heirs_of(&question, &listed, &mut named)?;
        let (implementations, unknown) = heirs.map_or_else(|| self.implementations_in(&question, &mut named), Ok)?;
        gaps.extend(unknown);
        gaps.extend(listed.generated_uses(&question));
        Ok(Record { runnables, implementations, examined, gaps, named })
    }
}

/// The code places of `file` that have no verdict: the ones that nothing defines, and the
/// declarations of the target that the list of references leaves out.
fn unsettled_in<'e>(
    question: &Question<'_>,
    file: &WorkspacePath,
    sites: Option<&'e mut Vec<Examined>>,
) -> Vec<&'e mut Examined> {
    let declares = |site: &Examined| {
        file == question.target_file
            && question
                .declarations
                .iter()
                .any(|at| at.start_byte == site.occurrence.start_byte)
    };
    sites
        .into_iter()
        .flatten()
        .filter(|site| site.occurrence.is_code)
        .filter(|site| match &site.said {
            Said::Listed => false,
            Said::Defined(definitions) => definitions.is_empty() || declares(site),
            _ => declares(site),
        })
        .collect()
}

/// The record of a provider that was asked nothing: each occurrence waits for a server that
/// had not finished loading.
fn not_asked(candidates: &BTreeMap<WorkspacePath, Candidate>, reason: &str) -> Record {
    let examined = candidates
        .iter()
        .map(|(file, candidate)| {
            let occurrences = candidate
                .occurrences
                .iter()
                .map(|occurrence| Examined {
                    occurrence: occurrence.clone(),
                    alias: None,
                    said: Said::NotReady(reason.to_owned()),
                })
                .collect();
            (file.clone(), occurrences)
        })
        .collect();
    Record {
        runnables: super::RunnableEvidence::default(),
        implementations: Vec::new(),
        examined,
        gaps: Vec::new(),
        named: BTreeMap::new(),
    }
}
