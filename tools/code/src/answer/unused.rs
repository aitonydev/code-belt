//! The judgment of `unused`: one declaration with the answer of `refs` for it.

use ait_core::Outcome;
use code_contract::{Declaration, Gap, Position, SymbolName, UnusedAnswer, UnusedDeclaration, UnusedOutcome, WorkspacePath};
use code_contract::{Limit, Provider, Refusal};
use std::collections::BTreeSet;

use super::refs_answer::{LIMITS, add_limits};

/// Only the locations and qualifications used by a declaration projection.
#[derive(Clone)]
pub(crate) struct Dependencies {
    pub(crate) consumers: BTreeSet<WorkspacePath>,
    pub(crate) used: bool,
    pub(crate) framework: bool,
    pub(crate) others: Vec<code_contract::OtherOccurrence>,
    pub(crate) provider: Provider,
    pub(crate) limits: Vec<Limit>,
}

pub(crate) type EvidenceOutcome = Outcome<Dependencies, Gap, Refusal>;

impl super::placing::Judged {
    pub(crate) fn dependencies(
        mut self,
        implementations: &[Declaration],
        runnable: bool,
        provider: Provider,
        extra: &[Limit],
    ) -> (Dependencies, Vec<Gap>, u32) {
        let consumers: BTreeSet<_> = self
            .references
            .iter()
            .map(|entry| entry.span.file())
            .chain(implementations.iter().map(|item| item.span.file()))
            .cloned()
            .collect();
        let related = self
            .others
            .iter()
            .any(|entry| matches!(entry.verdict, code_contract::Verdict::RelatedDeclaration {}));
        let mut limits = LIMITS.to_vec();
        add_limits(&mut limits, extra);
        let used = runnable || related || !consumers.is_empty();
        self.gaps
            .sort_by(|left, right| in_reading_order(left).cmp(&in_reading_order(right)));
        (
            Dependencies { consumers, used, framework: false, provider, limits, others: self.others },
            self.gaps,
            self.population,
        )
    }
}

#[cfg(test)]
pub(crate) fn summarized(refs: code_contract::RefsSymbolOutcome) -> EvidenceOutcome {
    let reduce = |value: code_contract::RefsAnswer| Dependencies {
        used: !value.nothing_depends_on_the_symbol(),
        consumers: value
            .references
            .iter()
            .map(|entry| entry.span.file())
            .chain(value.implementations.iter().map(|entry| entry.span.file()))
            .cloned()
            .collect(),
        framework: !value.framework_uses.is_empty(),
        others: value.others,
        provider: value.provider,
        limits: value.limits,
    };
    match refs {
        Outcome::Answered { value, coverage } => Outcome::Answered { value: reduce(value), coverage },
        Outcome::Incomplete { value, coverage } => Outcome::Incomplete { value: reduce(value), coverage },
        Outcome::Refused { refusal } => Outcome::Refused { refusal },
        Outcome::Unavailable { missing } => Outcome::Unavailable { missing },
        Outcome::Cancelled {} => Outcome::Cancelled {},
    }
}

pub(crate) struct Declared {
    pub name: SymbolName,
    pub declaration: Declaration,
    pub refs: EvidenceOutcome,
}

/// The outcome of `unused`.
///
/// A declaration is unused when its answer is complete and nothing depends on it. A listed
/// reference is real in an incomplete answer too, so such a declaration is used. A declaration
/// whose answer is incomplete and lists nothing is undecided: the gaps of its answer are gaps of
/// this one, and it is in the list of the undecided. A refusal for one declaration is a gap at its place.
///
/// `framework_uses` are the framework uses of the scope; a declaration that one of them reaches
/// is used, and its answer of `refs` says so, so it never reaches this judgment as unused. `limits`
/// are the limits that the framework sources and the second method bring to this answer.
pub(crate) fn unused(
    judged: Vec<Declared>,
    changed: BTreeSet<WorkspacePath>,
    mut gaps: Vec<Gap>,
    population: u32,
    mut answer: UnusedAnswer,
) -> UnusedOutcome {
    let (mut unused, mut undecided) = (Vec::new(), Vec::new());
    for Declared { name, declaration, refs } in judged {
        match Standing::of(refs, &declaration) {
            Standing::Unused => unused.push(UnusedDeclaration { name, declaration }),
            Standing::Used => {}
            Standing::Undecided(more) => {
                gaps.extend(more);
                undecided.push(UnusedDeclaration { name, declaration });
            }
        }
    }
    // An outside file can import a module for its side effects or re-export
    // a name it never spells. Only a stable graph can prove absence.
    if !changed.is_empty() {
        undecided.append(&mut unused);
        answer.unused_files.clear();
        gaps.extend(changed.into_iter().map(|file| {
            super::no_verdict(
                file,
                Vec::new(),
                "this file changed while the question ran. Ask again after saving".to_owned(),
            )
        }));
    }
    let order = |item: &UnusedDeclaration| {
        let span = &item.declaration.span;
        (span.file().clone(), span.start())
    };
    unused.sort_by_key(order);
    undecided.sort_by_key(order);
    gaps.sort_by(|left, right| in_reading_order(left).cmp(&in_reading_order(right)));
    gaps.dedup();
    let mut all_limits = LIMITS.to_vec();
    add_limits(&mut all_limits, &answer.limits);
    answer.unused = unused;
    answer.undecided = undecided;
    answer.limits = all_limits;
    Outcome::settle(answer, population, gaps)
}

/// Where the answer of `refs` leaves one declaration of `unused`.
enum Standing {
    Unused,
    Used,
    /// Neither, with the gaps that keep it undecided.
    Undecided(Vec<Gap>),
}

impl Standing {
    fn of(refs: EvidenceOutcome, declaration: &Declaration) -> Self {
        match refs {
            Outcome::Answered { value, .. } => Self::unused_if(!value.used),
            Outcome::Incomplete { value, coverage } => Self::undecided_if(!value.used, coverage.gaps()),
            Outcome::Refused { refusal } => no_verdict_at(declaration, refusal.to_string()),
            Outcome::Unavailable { missing } => no_verdict_at(declaration, format!("{} is missing", missing.what)),
            Outcome::Cancelled {} => no_verdict_at(
                declaration,
                "the question of refs was cancelled for this declaration, so it has no verdict".to_owned(),
            ),
        }
    }

    /// An incomplete answer decides only that something depends on the declaration.
    fn undecided_if(nothing_depends: bool, gaps: &[Gap]) -> Self {
        if nothing_depends {
            Self::Undecided(gaps.to_vec())
        } else {
            Self::Used
        }
    }

    const fn unused_if(nothing_depends: bool) -> Self {
        if nothing_depends {
            Self::Unused
        } else {
            Self::Used
        }
    }
}

/// A declaration undecided because its own answer has no verdict, for this reason.
fn no_verdict_at(declaration: &Declaration, reason: String) -> Standing {
    Standing::Undecided(vec![crate::answer::no_verdict(
        declaration.span.file().clone(),
        vec![declaration.span.start()],
        reason,
    )])
}

/// The order of the gaps in an answer: by path, so the gaps of one file stand together, then
/// what was not read before what has no verdict, then by place.
pub(super) fn in_reading_order(gap: &Gap) -> (&str, u8, &[Position], &str) {
    let rank = match gap {
        Gap::UnreadableFile { .. } | Gap::UnreadableFolder { .. } => u8::from(matches!(gap, Gap::UnreadableFolder { .. })),
        Gap::MethodsDisagree { .. } | Gap::SourcesDisagree { .. } | Gap::PublicPackageExport { .. } => 2,
        // What was asked and has no verdict (3) before what was not asked (4).
        Gap::NoVerdict { .. } | Gap::ProviderNotReady { .. } => 3 + u8::from(matches!(gap, Gap::ProviderNotReady { .. })),
        Gap::UnownedFile { .. } | Gap::UnparsedFile { .. } => 5,
        _ => 6,
    };
    (
        gap.location().map_or("", WorkspacePath::as_str),
        rank,
        gap.positions(),
        gap_detail(gap),
    )
}

/// A tie break for gaps of the same kind at the same place.
fn gap_detail(gap: &Gap) -> &str {
    match gap {
        Gap::UnreadableFile { reason, .. }
        | Gap::UnreadableFolder { reason, .. }
        | Gap::NoVerdict { reason, .. }
        | Gap::ProviderNotReady { reason, .. } => reason,
        Gap::UnresolvedImport { specifier, .. } => specifier,
        Gap::EvidenceSourceUnavailable { program, .. } => program,
        _ => "",
    }
}
