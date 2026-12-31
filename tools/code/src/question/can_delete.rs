//! Live deletion judgments in request order. A target that cannot be judged is named by a gap of
//! the whole answer, and every other target still gets its own answer.

use std::cell::OnceCell;
use std::path::Path;

use ait_core::Outcome;
use code_contract::{
    CanDeleteAnswer, CanDeleteEntry, CanDeleteMany, CanDeleteOutcome, CanDeleteRefusal, Consideration, Gap, MAX_TARGETS,
    Position, Refs, RefsOutcome, RefsSymbolOutcome, RefsValue, Refusal, Selector, WorkspacePath,
};

use super::selection::declarations;
use crate::answer::{self, Qualification, Second, Verdict};
use crate::conventions::dead_code::read_second;
use crate::provider::Language;
use crate::shown::Text;
use crate::{Code, syntax, workspace};

mod by_name;
mod file;
mod go;
mod overrides;
mod python;

pub(super) use python::{BuiltNames, built_beside};

/// The statement and the non-reference occurrences a language can use implicitly.
pub(super) struct ImplicitUses<'a> {
    pub(super) name: &'a code_contract::SymbolName,
    pub(super) declarations: &'a [code_contract::Declaration],
    pub(super) others: &'a [code_contract::OtherOccurrence],
}

/// What the targets of one request share, each read at most once.
#[derive(Default)]
struct Shared {
    second: OnceCell<Second>,
    built_names: BuiltNames,
}

impl Code {
    /// What refers to each target, in request order. A request with no target, or with more than
    /// `MAX_TARGETS`, is refused before any target is asked.
    pub(crate) fn can_delete_many(&self, request: &CanDeleteMany, stop: impl Fn() -> bool) -> CanDeleteOutcome {
        let files = match checked_files(request) {
            Ok(files) => files,
            Err(refusal) => return Outcome::Refused { refusal },
        };
        let shared = Shared::default();
        let mut judged = Vec::with_capacity(files.len());
        for (target, file) in request.targets.iter().zip(files) {
            if stop() {
                return Outcome::Cancelled {};
            }
            let request = Refs { expect: None, target: target.clone(), usage: None, depth: None };
            let outcome = self.judge_entry(&request, &file, &stop, &shared);
            judged.push((file, CanDeleteEntry { target: target.clone(), outcome }));
        }
        settle(judged)
    }

    fn judge_entry(&self, request: &Refs, file: &WorkspacePath, stop: &dyn Fn() -> bool, shared: &Shared) -> RefsOutcome {
        if matches!(&request.target, Selector::Symbol { file, .. } if !file::declares_names(file)) {
            let outcome = self.judge_symbol(request, file, stop, shared);
            return into_refs(outcome, |answer| RefsValue::Symbol(Box::new(answer)));
        }
        self.can_delete_file(request, stop).map_or_else(
            || Outcome::Refused { refusal: Refusal::NoProviderForFile { file: file.clone() } },
            |outcome| into_refs(outcome, |answer| RefsValue::File(Box::new(answer))),
        )
    }
}

fn into_refs<T>(outcome: Outcome<T, Gap, Refusal>, value_of: impl FnOnce(T) -> RefsValue) -> RefsOutcome {
    match outcome {
        Outcome::Answered { value, coverage } => Outcome::Answered { value: value_of(value), coverage },
        Outcome::Incomplete { value, coverage } => Outcome::Incomplete { value: value_of(value), coverage },
        Outcome::Refused { refusal } => Outcome::Refused { refusal },
        Outcome::Unavailable { missing } => Outcome::Unavailable { missing },
        Outcome::Cancelled {} => Outcome::Cancelled {},
    }
}

impl Code {
    /// What refers to one target, as `can-delete` asks it: the question of `refs`, qualified by the
    /// second method when the target is a TypeScript symbol.
    pub(crate) fn can_delete_one(&self, request: &Refs, stop: impl Fn() -> bool) -> RefsSymbolOutcome {
        match request.target.symbol() {
            Ok((file, _, _)) => {
                let request = Refs { expect: Some(code_contract::ListExpectation::None), ..request.clone() };
                self.judge_symbol(&request, file, &stop, &Shared::default())
            }
            Err(_) => self.refs(request, stop),
        }
    }

    /// Only a possible yes needs an independent dead-code report. Share one within
    /// this request, including its gaps, without caching across workspace edits.
    fn judge_symbol(
        &self,
        request: &Refs,
        file: &WorkspacePath,
        stop: &dyn Fn() -> bool,
        shared: &Shared,
    ) -> RefsSymbolOutcome {
        let outcome = self.with_shared_declaration(self.refs(request, stop), &request.target);
        let (Outcome::Answered { value, .. } | Outcome::Incomplete { value, .. }) = &outcome else {
            return outcome;
        };
        if !value.nothing_depends_on_the_symbol() {
            return outcome;
        }
        if Language::of(Path::new(file.as_str())) != Some(Language::TypeScript) {
            let uses =
                ImplicitUses { name: value.symbol.name(), declarations: value.symbol.declarations(), others: &value.others };
            let gaps = self.unlisted_uses(&uses, file, &shared.built_names, stop);
            let judged = answer::with_gaps(outcome, gaps);
            return if stop() {
                Outcome::Cancelled {}
            } else {
                judged
            };
        }
        let second = shared
            .second
            .get_or_init(|| read_second(&self.workspace, stop, true));
        let here = value
            .symbol
            .declarations()
            .iter()
            .find(|declaration| declaration.span.file() == file);
        let verdict = Verdict {
            file,
            name: value
                .symbol
                .name()
                .parts()
                .last()
                .map_or("", String::as_str),
            line: here.map_or("", |declaration| declaration.line_text.as_str()),
            at: here
                .map(|declaration| declaration.span.start())
                .into_iter()
                .collect(),
            native: &value.provider,
            unused: Some(true),
        };
        let Qualification { gaps, limits } = second.qualify(&verdict);
        answer::with_limits(answer::with_gaps(outcome, gaps), &limits)
    }

    /// The answer with the names that one statement declares with the target, when there are any.
    fn with_shared_declaration(&self, outcome: RefsSymbolOutcome, target: &Selector) -> RefsSymbolOutcome {
        if !matches!(
            outcome,
            Outcome::Answered { .. } | Outcome::Incomplete { .. }
        ) {
            return outcome;
        }
        match self.shared_declaration(target) {
            Ok(None) => outcome,
            Ok(Some(shared)) => answer::with_consideration(outcome, shared),
            Err(gap) => answer::with_gaps(outcome, vec![gap]),
        }
    }

    fn shared_declaration(&self, target: &Selector) -> Result<Option<Consideration>, Gap> {
        let Ok((file, name, line)) = target.symbol() else {
            return Ok(None);
        };
        let unread = |reason: String| Gap::UnreadableFile { file: file.clone(), reason };
        let language = workspace::source_language(file).map_err(|refusal| unread(refusal.to_string()))?;
        let text = workspace::target_text(&self.workspace, file).map_err(|refusal| unread(refusal.to_string()))?;
        let found = match declarations(file, language, &text, name, line) {
            // A macro call declares it, so no statement of the syntax names others beside it.
            Err(Refusal::SymbolNotFound { .. }) => return Ok(None),
            found => found.map_err(|refusal| unread(refusal.to_string()))?,
        };
        let Some((node, names)) = found
            .iter()
            .find_map(|each| syntax::declared_beside(&text, file, each.start_byte))
        else {
            return Ok(None);
        };
        let at = Text::new(file, &text)
            .span(node.start, node.end)
            .map_err(unread)?;
        Ok(Some(Consideration::SharedDeclaration { names, at }))
    }

    /// Evidence for languages that can use a name outside a reference list.
    pub(super) fn unlisted_uses(
        &self,
        value: &ImplicitUses<'_>,
        file: &WorkspacePath,
        built_names: &BuiltNames,
        stop: &dyn Fn() -> bool,
    ) -> Vec<Gap> {
        match Language::of(Path::new(file.as_str())) {
            Some(Language::Go) => self.renumbered(value, file),
            Some(Language::Java) => self.loaded_by_name(value, file),
            Some(Language::Python) => self.used_at_runtime(value, file, built_names, stop),
            Some(Language::Ruby) => self.overridden(value, file, stop),
            _ => Vec::new(),
        }
    }
}

/// Where the target is declared in its own file.
fn declared_in(value: &ImplicitUses<'_>, file: &WorkspacePath) -> Vec<Position> {
    value
        .declarations
        .iter()
        .filter(|declaration| declaration.span.file() == file)
        .map(|declaration| declaration.span.start())
        .collect()
}

/// The file of each target, when the request can run: it names at least one target, no more than
/// `MAX_TARGETS`, and each target is a symbol, file or anchor. Other requests are refused whole.
fn checked_files(request: &CanDeleteMany) -> Result<Vec<WorkspacePath>, CanDeleteRefusal> {
    if request.targets.is_empty() {
        return Err(CanDeleteRefusal::NoTargets {});
    }
    if request.targets.len() > MAX_TARGETS {
        return Err(CanDeleteRefusal::TooManyTargets {});
    }
    request
        .targets
        .iter()
        .map(|target| match target {
            Selector::Symbol { file, .. } | Selector::File { file } | Selector::Anchor { file, .. } => Ok(file.clone()),
            _ => Err(CanDeleteRefusal::SymbolTargetRequired {}),
        })
        .collect()
}

/// The answer of the request from the answers of its targets. A target that was refused or is
/// unavailable has no verdict, so it becomes a gap of the request; a cancelled target cancels it.
fn settle(judged: Vec<(WorkspacePath, CanDeleteEntry)>) -> CanDeleteOutcome {
    if judged
        .iter()
        .any(|(_, entry)| matches!(entry.outcome, Outcome::Cancelled {}))
    {
        return Outcome::Cancelled {};
    }
    let population = judged.iter().fold(0_u32, |sum, (_, entry)| {
        sum.saturating_add(population_of(&entry.outcome))
    });
    let gaps = judged
        .iter()
        .flat_map(|(file, entry)| gaps_of(file, &entry.outcome))
        .collect();
    let entries = judged.into_iter().map(|(_, entry)| entry).collect();
    Outcome::settle(CanDeleteAnswer { entries }, population, gaps)
}

/// The places that one target's answer gives a verdict for: all of an answer's, and the places
/// that an incomplete answer does judge.
const fn population_of(outcome: &RefsOutcome) -> u32 {
    match outcome {
        Outcome::Answered { coverage, .. } => coverage.population,
        Outcome::Incomplete { coverage, .. } => coverage.population(),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => 0,
    }
}

/// The gaps that one target's answer carries. A target with no verdict is named by its file.
fn gaps_of(file: &WorkspacePath, outcome: &RefsOutcome) -> Vec<Gap> {
    match outcome {
        Outcome::Incomplete { coverage, .. } => coverage.gaps().to_vec(),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } => {
            vec![answer::no_verdict(
                file.clone(),
                Vec::new(),
                unjudged_reason(outcome),
            )]
        }
        Outcome::Answered { .. } | Outcome::Cancelled {} => Vec::new(),
    }
}

/// Why a target has no verdict, in words that say which outcome it ended with.
fn unjudged_reason(outcome: &RefsOutcome) -> String {
    match outcome {
        Outcome::Unavailable { .. } => {
            "the deletion question is unavailable for this target, so none of its places has a verdict".to_owned()
        }
        _ => "the deletion question is refused for this target, so none of its places has a verdict".to_owned(),
    }
}
