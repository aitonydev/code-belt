//! The answer of `refs`: the outcome, its limits and the order of its verdicts.

use std::collections::{BTreeMap, HashSet};
use std::num::NonZeroU32;
use std::sync::Arc;

use ait_core::Outcome;
use code_contract::{
    CompilerRegistration, Consideration, Declaration, Gap, Limit, Position, Provider, RefsAnswer, RefsSymbolOutcome,
    ShownDeclaration, Span, SymbolKind, WorkspacePath,
};

use super::consideration::take_care;
use super::placing::Judged;
use super::unused::in_reading_order;
use super::verdict::{Definition, Examined, Target};
use crate::conventions::Frameworks;
use crate::shown::PlaceFacts;
use crate::workspace::Occurrence;

/// The outcome of `refs`.
///
/// Every occurrence has exactly one end: a reference, another occurrence with its verdict, or
/// a place in an evidence gap. `not_examined` holds the gaps for what was never read. With any
/// gap the outcome is incomplete, so "no reference" is said only when every occurrence has a
/// verdict.
pub(crate) fn refs(
    target: Target<'_>,
    examined: BTreeMap<WorkspacePath, Vec<Examined>>,
    facts: &BTreeMap<WorkspacePath, Arc<PlaceFacts>>,
    not_examined: Vec<Gap>,
    snapshot: String,
    provider: Provider,
    implementations: Vec<Declaration>,
) -> Result<RefsSymbolOutcome, String> {
    reconcile(&target, examined, facts, not_examined)?.settle(target, snapshot, provider, implementations)
}

pub(crate) fn reconcile(
    target: &Target<'_>,
    examined: BTreeMap<WorkspacePath, Vec<Examined>>,
    facts: &BTreeMap<WorkspacePath, Arc<PlaceFacts>>,
    not_examined: Vec<Gap>,
) -> Result<Judged, String> {
    let declared: HashSet<usize> = target
        .declarations
        .iter()
        .map(|declaration| declaration.start_byte)
        .collect();
    let declared_at: HashSet<(u32, u32)> = target.declarations.iter().map(Occurrence::place).collect();
    let names: Vec<Position> = target
        .declarations
        .iter()
        .map(|declaration| declaration.position)
        .collect();
    // ruby-lsp defines a method by the range of its whole `def`, which starts before the name on
    // the name's line; a range that only encloses the line (a class) is another symbol, and one
    // from the first character of the file names the module (an import's path).
    let first = Position { line: NonZeroU32::MIN, column: NonZeroU32::MIN };
    let encloses_a_name = |span: &Span| {
        span.start() != first
            && names
                .iter()
                .any(|name| span.start().line == name.line && span.start() <= *name && *name < span.end())
    };
    let is_the_target = |definition: &Definition| {
        definition.file.as_ref() == Some(target.file)
            && (declared_at.contains(&definition.place) || definition.span.as_ref().is_some_and(encloses_a_name))
    };

    let mut judged = Judged { gaps: not_examined, ..Judged::default() };
    for (file, occurrences) in examined {
        let is_declared = |occurrence: &Occurrence| file == *target.file && declared.contains(&occurrence.start_byte);
        judged.file(
            &file,
            occurrences,
            facts.get(&file).map(Arc::as_ref),
            is_declared,
            is_the_target,
        )?;
    }
    Ok(judged)
}

/// Adds the framework uses of the target's file to an answer of `refs`, with the limit that a
/// convention source brings. An outcome without an answer has no list to add to. A convention source
/// that could not be read is a gap only when nothing else uses the symbol.
pub(crate) fn with_framework_uses(
    outcome: RefsSymbolOutcome,
    frameworks: &Frameworks,
    file: &WorkspacePath,
) -> RefsSymbolOutcome {
    let unread = if nothing_depends(&outcome) {
        frameworks.unread().to_vec()
    } else {
        Vec::new()
    };
    let outcome = with_gaps(outcome, unread);
    decorate(outcome, |value| {
        let erased = is_erased(&value.shown);
        value.framework_uses = frameworks.uses_where(|used| used == file && !erased);
        add_limits(&mut value.limits, frameworks.limits());
    })
}

/// Whether each declaration is an exported TypeScript type. A framework loads what a file holds
/// when it runs, and these are gone by then. A declaration file is all types, so it keeps its use.
pub(crate) fn is_erased(shown: &[ShownDeclaration]) -> bool {
    !shown.is_empty()
        && shown.iter().all(|declaration| {
            let file = declaration.span.file().as_str();
            declaration.exported
                && matches!(
                    declaration.kind,
                    SymbolKind::Interface | SymbolKind::TypeAlias
                )
                && [".ts", ".tsx", ".mts", ".cts"]
                    .iter()
                    .any(|ending| file.ends_with(ending))
                && !file.contains(".d.")
        })
}

/// Adds limits to an answer of `refs`. An outcome without an answer has no list to add to.
pub(crate) fn with_limits(outcome: RefsSymbolOutcome, limits: &[Limit]) -> RefsSymbolOutcome {
    decorate(outcome, |value| add_limits(&mut value.limits, limits))
}

/// Records source-declared compiler registrations without treating them as text references.
pub(crate) fn with_compiler_registrations(
    outcome: RefsSymbolOutcome,
    registrations: Vec<CompilerRegistration>,
) -> RefsSymbolOutcome {
    decorate(outcome, |value| {
        value.compiler_registrations = registrations;
    })
}

/// Adds native declaration associations and the projection's explicit limits.
pub(crate) fn with_runnables(
    outcome: RefsSymbolOutcome,
    runnables: Vec<code_contract::Runnable>,
    limits: &[Limit],
) -> RefsSymbolOutcome {
    decorate(outcome, |value| {
        value.runnables = runnables;
        add_limits(&mut value.limits, limits);
    })
}

/// Adds one thing that a change of the symbol must take care of.
pub(crate) fn with_consideration(outcome: RefsSymbolOutcome, consideration: Consideration) -> RefsSymbolOutcome {
    decorate(outcome, |value| value.take_care.push(consideration))
}

/// Applies one change to the answer of an outcome that has one, and keeps its coverage.
fn decorate(outcome: RefsSymbolOutcome, change: impl FnOnce(&mut RefsAnswer)) -> RefsSymbolOutcome {
    match outcome {
        Outcome::Answered { mut value, coverage } => {
            change(&mut value);
            Outcome::Answered { value, coverage }
        }
        Outcome::Incomplete { mut value, coverage } => {
            change(&mut value);
            Outcome::Incomplete { value, coverage }
        }
        other => other,
    }
}

/// Adds each limit that the list does not hold yet, so that a limit is named once.
pub(super) fn add_limits<'a>(list: &mut Vec<Limit>, more: impl IntoIterator<Item = &'a Limit>) {
    for limit in more {
        if !list.contains(limit) {
            list.push(limit.clone());
        }
    }
}

/// Whether nothing refers to the symbol, in an answer that examined every place it has, complete or
/// not. A place that could not be examined is a gap of the answer, and it is not a reference.
pub(super) fn nothing_depends(outcome: &RefsSymbolOutcome) -> bool {
    match outcome {
        Outcome::Answered { value, .. } | Outcome::Incomplete { value, .. } => value.nothing_depends_on_the_symbol(),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => false,
    }
}

/// The outcome of `refs` with more gaps. A complete answer becomes incomplete with them, and an
/// incomplete answer keeps its own gaps beside those that it does not name yet. Any other outcome has no answer to qualify.
pub(crate) fn with_gaps(outcome: RefsSymbolOutcome, extra: Vec<Gap>) -> RefsSymbolOutcome {
    if extra.is_empty() {
        return outcome;
    }
    match outcome {
        Outcome::Answered { value, coverage } => Outcome::settle(value, coverage.population, extra),
        Outcome::Incomplete { value, coverage } => {
            let population = coverage.population();
            let known = coverage.gaps();
            let new = extra.into_iter().filter(|gap| !known.contains(gap));
            let gaps = known.iter().cloned().chain(new).collect();
            Outcome::settle(value, population, gaps)
        }
        other @ (Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {}) => other,
    }
}

impl Judged {
    /// Orders the collected evidence and builds the public answer.
    pub(crate) fn settle(
        self,
        target: Target<'_>,
        snapshot: String,
        provider: Provider,
        implementations: Vec<Declaration>,
    ) -> Result<RefsSymbolOutcome, String> {
        let Self { mut references, mut others, mut gaps, population } = self;

        let in_order = |left: &Span, right: &Span| {
            left.file()
                .cmp(right.file())
                .then(left.start().cmp(&right.start()))
        };
        references.sort_by(|left, right| in_order(&left.span, &right.span));
        others.sort_by(|left, right| in_order(&left.span, &right.span));
        gaps.sort_by(|left, right| in_reading_order(left).cmp(&in_reading_order(right)));
        Ok(Outcome::settle(
            RefsAnswer {
                unfiltered_dependency: None,
                symbol: target.symbol()?,
                next: target.next(),
                shown: target.shown.to_vec(),
                take_care: take_care(&references),
                references,
                implementations,
                framework_uses: Vec::new(),
                compiler_registrations: Vec::new(),
                runnables: Vec::new(),
                chain: None,
                others,
                limits: LIMITS.to_vec(),
                snapshot,
                provider,
            },
            population,
            gaps,
        ))
    }
}

/// The kinds of use that no answer of Code Belt claims to cover.
pub(super) const LIMITS: [Limit; 5] = [
    Limit::ComputedPropertyName,
    Limit::NameBuiltFromStrings,
    Limit::ConsumerOutsideTheWorkspace,
    Limit::OtherLanguage,
    Limit::FileIgnoredByGit,
];
