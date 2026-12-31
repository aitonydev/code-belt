//! Which declarations of a scope nothing in the workspace refers to. Each declaration of the scope
//! is judged by the question of `refs`, with one provider session for each language of the scope.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use code_contract::{FileRole, Gap, Position, Refusal, Unused, UnusedOutcome, WorkspacePath};

use crate::Code;
use crate::conventions;
use crate::provider::{AHEAD, Ahead, LANGUAGES, LOAD_BOUND, Language, Named, Provider};
use crate::session::service;
use crate::workspace::{self, Hits, Occurrence, Scan, View};

use super::ending::with_retries;
use super::judge::{Judging, judge};
use super::{Ending, no_supported_sources, settled_answer};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum DeclarationQuestion<'a> {
    Unused,
    ExportConsumers(&'a BTreeMap<WorkspacePath, BTreeSet<Position>>),
    TestReach,
}

impl DeclarationQuestion<'_> {
    fn needs_file(self, file: &WorkspacePath, language: Language) -> bool {
        if language.profile().population == crate::provider::Population::TopLevel && file.as_str().ends_with(".d.ts") {
            return false;
        }
        match self {
            Self::TestReach => FileRole::of(file) == FileRole::Product,
            Self::Unused | Self::ExportConsumers(_) => true,
        }
    }

    fn includes(self, file: &WorkspacePath, at: Position) -> bool {
        match self {
            Self::Unused | Self::TestReach => true,
            Self::ExportConsumers(exports) => exports.get(file).is_some_and(|places| places.contains(&at)),
        }
    }

    const fn languages(self) -> &'static [Language] {
        match self {
            // A language that is read and not judged would answer that nothing in it is unused.
            Self::Unused => &LANGUAGES,
            Self::TestReach => &[
                Language::TypeScript,
                Language::Rust,
                Language::Python,
                Language::Go,
                Language::Java,
            ],
            Self::ExportConsumers(_) => &[Language::TypeScript],
        }
    }
}

/// A single unsupported file is refused. An unreadable population must
/// still report its gaps, even if there are no other files to judge.
fn admit_scope(scope: Option<&WorkspacePath>, files: &workspace::Sources, gaps: &[Gap]) -> Result<(), Refusal> {
    let unsupported = matches!(gaps, [Gap::UnreadLanguage { file, .. }] if Some(file) == scope);
    if files.is_empty() && (gaps.is_empty() || unsupported) {
        return Err(
            scope.map_or_else(no_supported_sources, |file| Refusal::NoProviderForFile {
                file: file.clone(),
            }),
        );
    }
    Ok(())
}

struct Placed<'a> {
    file: &'a WorkspacePath,
    named: &'a Named,
    scan: Arc<Scan>,
    at: Occurrence,
    limits: Vec<Gap>,
}

fn reference_window<'a>(work: &'a [Placed<'_>], evidence: &crate::provider::Evidence) -> (usize, Vec<Ahead<'a>>) {
    let mut ahead = Vec::with_capacity(AHEAD);
    let mut count = 0;
    for entry in work {
        count += 1;
        if !evidence.witnessed(entry.file, entry.at.place()) {
            ahead.push(Ahead { file: entry.file, place: entry.at.place(), candidates: &entry.scan.candidates });
        }
        if ahead.len() == AHEAD {
            break;
        }
    }
    (count, ahead)
}

impl Judging {
    fn loading(&mut self, provider: &Provider, file: &WorkspacePath) -> bool {
        let Some(reason) = provider.not_ready() else {
            return false;
        };
        if matches!(self.gaps.last(), Some(Gap::ProviderNotReady {file:known,..}) if known == file) {
            return true;
        }
        self.gaps
            .push(Gap::ProviderNotReady { file: file.clone(), at: Vec::new(), reason: reason.to_owned() });
        true
    }

    /// Keep the provider window full even when most declarations already have a use.
    /// The original order matters for projecting the document's runnables once.
    fn judge_ready(
        &mut self,
        provider: &mut Provider,
        evidence: &mut crate::provider::Evidence,
        work: Vec<Placed<'_>>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        let mut pending = work.into_iter();
        while !pending.as_slice().is_empty() {
            let (count, ahead) = reference_window(pending.as_slice(), evidence);
            provider.prefetch_references(&ahead, stop)?;
            for entry in pending.by_ref().take(count) {
                if self.loading(provider, entry.file) {
                    continue;
                }
                judge(
                    provider,
                    entry.file,
                    entry.named,
                    (&entry.scan, entry.at, entry.limits),
                    evidence,
                    self,
                    stop,
                )?;
            }
        }
        Ok(())
    }
}

impl Code {
    /// Which declarations in a scope nothing in the workspace refers to. Each is judged by the
    /// question of `refs`, with one provider session for each language of the scope.
    pub(crate) fn unused(&self, request: &Unused, stop: impl Fn() -> bool) -> UnusedOutcome {
        if let Some(outcome) = self.format_unused(request, &stop) {
            return outcome;
        }
        if let Some(outcome) = self.kept(|| service::Question::Unused(request.clone()), &stop) {
            return outcome;
        }
        settled_answer(with_retries(|attempt| {
            self.judge_unused(request.scope.as_ref(), attempt, &stop)
                .map(|(files, judging)| judging.answer(&files))
        }))
    }

    pub(super) fn judge_declarations(
        &self,
        view: &View,
        scope: Option<&WorkspacePath>,
        question: DeclarationQuestion<'_>,
        stop: &dyn Fn() -> bool,
        (files, gaps): (workspace::Sources, Vec<Gap>),
    ) -> Result<(workspace::Sources, Judging), Ending> {
        admit_scope(scope, &files, &gaps)?;
        let selected: Vec<_> = files
            .iter()
            .filter(|(file, (language, _))| question.needs_file(file, *language))
            .collect();
        let (frameworks, convention_gaps) = conventions::for_sources(
            &self.workspace,
            selected.iter().map(|(file, _)| *file),
            stop,
        );
        let mut judging = Judging {
            gaps,
            frameworks,
            convention_gaps,
            projection: match question {
                DeclarationQuestion::Unused => crate::provider::Projection::Existence,
                _ => crate::provider::Projection::Consumers,
            },
            read: files
                .iter()
                .map(|(file, (_, text))| (file.clone(), blake3::hash(text.as_bytes())))
                .collect(),

            ..Judging::default()
        };
        for &language in question.languages() {
            let of_language: Vec<(&WorkspacePath, &String)> = selected
                .iter()
                .copied()
                .filter(|(_, (of, _))| *of == language)
                .map(|(file, (_, text))| (file, text))
                .collect();
            if !of_language.is_empty() {
                let ((), info) = self.ask_provider_within(language, LOAD_BOUND, stop, |provider| {
                    self.judge_language(
                        provider,
                        (language, &of_language),
                        (view, question),
                        &mut judging,
                        stop,
                    )
                })?;
                judging.providers.push((language, info));
            }
        }
        Ok((files, judging))
    }

    /// Judges every declaration of the files of one language, with one provider session.
    fn judge_language(
        &self,
        provider: &mut Provider,
        (language, files): (Language, &[(&WorkspacePath, &String)]),
        (view, question): (&View, DeclarationQuestion<'_>),
        judging: &mut Judging,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        judging
            .limits
            .extend(language.profile().limits.iter().cloned());
        let files: Vec<_> = files
            .iter()
            .copied()
            .filter(|(file, _)| !judging.loading(provider, file))
            .collect();
        if files.is_empty() {
            return Ok(());
        }
        let population = provider.declarations_in(&files, stop)?;
        let names = population
            .iter()
            .flatten()
            .filter_map(|item| item.name.last().cloned())
            .collect();
        let hits = view.spelling(language, &names, stop)?;
        if question != DeclarationQuestion::Unused {
            view.searched(language, names, workspace::Digests::new());
        }
        let mut evidence = crate::provider::Evidence::default();
        evidence.find_uses(
            provider,
            judging.projection,
            &files,
            &population,
            &hits,
            stop,
        )?;
        let accounting = conventions::decorators::Accounting {
            purpose: conventions::decorators::Purpose::Existence,
            // Only a Java repository is published by Spring Data REST.
            data_rest: language == Language::Java && conventions::decorators::data_rest(&self.workspace),
        };
        let mut work = Vec::new();
        for ((file, text), declared) in files.into_iter().zip(&population) {
            work.extend(self.prepare_file(
                (language, accounting),
                (&hits, file, text),
                (declared, question),
                judging,
                stop,
            )?);
        }
        judging.judge_ready(provider, &mut evidence, work, stop)
    }

    /// Every named declaration contributes its reads and placement failures to the snapshot.
    fn prepare_file<'a>(
        &self,
        (language, accounting): (Language, conventions::decorators::Accounting),
        (corpus, file, text): (&Hits, &'a WorkspacePath, &str),
        (declared, question): (&'a [Named], DeclarationQuestion<'_>),
        judging: &mut Judging,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Placed<'a>>, Ending> {
        // The decorators that a framework reads are in the syntax outline, which Rust has not.
        let outline = (language != Language::Rust)
            .then(|| crate::syntax::outline::kept(text, file))
            .flatten();
        let root = self.workspace();
        let source = crate::shown::Text::new(file, text);
        let attributes = crate::graph::rust_attribute_coverage(&self.workspace, file, text, stop)?;
        judging
            .compiler_registrations
            .extend(attributes.registrations());
        judging.keep_reads(
            attributes
                .read
                .iter()
                .map(|(file, digest)| (file.clone(), *digest)),
        )?;
        let limits = |at: &Occurrence| {
            let decorators = outline
                .as_ref()
                .map(|outline| source.decorator_gaps(outline, std::iter::once(at.start_byte), accounting))
                .transpose()
                .map_err(super::answer_failed)?;
            let attributes = attributes.gaps_for([at.start_byte]).into_iter();
            Ok::<Vec<Gap>, Ending>(attributes.chain(decorators.into_iter().flatten()).collect())
        };

        let mut selected = Vec::with_capacity(declared.len());
        for named in declared {
            Ending::check_stop(stop)?;
            match declaration_of(root, corpus, file, named)? {
                Ok((scan, at)) => {
                    judging.keep_reads(
                        scan.candidates
                            .iter()
                            .map(|(path, candidate)| (path.clone(), candidate.digest)),
                    )?;
                    if question.includes(file, at.position) {
                        selected.push(Placed { file, named, scan, limits: limits(&at)?, at });
                    }
                }
                Err(gap) => judging.gaps.push(gap),
            }
        }
        Ok(selected)
    }
}

/// The candidate files of a declaration that the provider names, and its occurrence. `Err`
/// inside: the text does not spell the name where the provider says it is declared.
fn declaration_of(
    root: &Path,
    corpus: &Hits,
    file: &WorkspacePath,
    named: &Named,
) -> Result<Result<(Arc<Scan>, Occurrence), Gap>, Ending> {
    let spelled = named.name.last().map_or("", String::as_str);
    let mut scan = Arc::clone(corpus.scan(spelled)?);
    if !scan.candidates.contains_key(file) {
        let candidate =
            workspace::read(root, file, spelled).map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })?;
        Arc::make_mut(&mut scan)
            .candidates
            .insert(file.clone(), candidate);
    }
    let at = scan.candidates.get(file).and_then(|candidate| {
        candidate
            .occurrences
            .iter()
            .find(|occurrence| occurrence.place() == named.place)
    });
    Ok(match at.cloned() {
        Some(occurrence) => Ok((scan, occurrence)),
        None => Err(crate::answer::no_verdict(
            file.clone(),
            Vec::new(),
            format!(
                "the provider names a declaration of {} on line {}, and the text does not spell it there",
                named.name.join("."),
                named.place.0 + 1
            ),
        )),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn unused_judges_every_language_that_has_a_provider() {
        assert_eq!(
            super::DeclarationQuestion::Unused.languages(),
            crate::provider::LANGUAGES
        );
    }
}
