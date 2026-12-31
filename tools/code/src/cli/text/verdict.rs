//! The text of one `can-delete`: the answer of `refs`, read as yes, no or neither on its own line.

use ait_cli::count_noun as count;
use code_contract::{Gap, RefsAnswer, RefsSymbolOutcome, SymbolName};

use super::Asked;
use super::evidence::with_coverage;
use super::refs::render;

/// The text of one `can-delete`: the same answer, read as yes, no or neither on a first line of
/// its own. An outcome without an answer has no such line.
pub(crate) fn can_delete(asked: &Asked<'_>, outcome: &RefsSymbolOutcome) -> String {
    with_coverage(outcome, |answer, gaps, _, population| {
        symbol_verdict(asked, answer, gaps, population)
    })
}

fn symbol_verdict(asked: &Asked<'_>, value: &RefsAnswer, gaps: &[Gap], population: u32) -> String {
    let verdict = verdict(value, gaps);
    format!("{verdict}\n{}", render(asked, value, gaps, population))
}

/// Yes, no or neither, in one line with its reason.
pub(super) fn verdict(value: &RefsAnswer, gaps: &[Gap]) -> String {
    if gaps.is_empty() {
        answered_verdict(value.symbol.name(), value)
    } else {
        incomplete_verdict(value.symbol.name(), value)
    }
}

/// The first line of `can-delete` for a complete answer: yes, or no with its reason.
fn answered_verdict(name: &SymbolName, answer: &RefsAnswer) -> String {
    if answer.nothing_depends_on_the_symbol() {
        unused_verdict(name, answer)
    } else if !answer.references.is_empty() {
        format!(
            "no: {} to {name}",
            count(answer.references.len(), "reference")
        )
    } else if !answer.compiler_registrations.is_empty() {
        format!(
            "no: {} declared for {name}",
            count(answer.compiler_registrations.len(), "compiler registration")
        )
    } else if !answer.runnables.is_empty() {
        format!(
            "no: {} reported for {name}",
            count(answer.runnables.len(), "runnable")
        )
    } else if !answer.framework_uses.is_empty() {
        format!(
            "no: no reference to {name}, and {} of it",
            count(answer.framework_uses.len(), "framework use")
        )
    } else {
        let ties = [
            (answer.implementations.len(), "implementation"),
            (answer.related_declarations().count(), "related declaration"),
        ]
        .into_iter()
        .filter(|(found, _)| *found > 0)
        .map(|(found, noun)| count(found, noun))
        .collect::<Vec<_>>()
        .join(" and ");
        format!("no: no reference to {name}, and {ties} tied to it")
    }
}

/// Yes, unless the statement that declares the symbol declares other names too.
fn unused_verdict(name: &SymbolName, answer: &RefsAnswer) -> String {
    answer.shared_with().map_or_else(
        || format!("yes: no reference to {name} in this workspace"),
        |names| {
            format!(
                "no: no reference to {name}, but one statement declares it with {}",
                names.join(", ")
            )
        },
    )
}

/// The first line of `can-delete` for an incomplete answer. One reference that the answer lists is
/// proof enough of a no. With none, the evidence gaps are what is left to judge, and the line says so.
fn incomplete_verdict(name: &SymbolName, answer: &RefsAnswer) -> String {
    if answer.nothing_depends_on_the_symbol() {
        format!("neither: no reference to {name} was found; it can go if no evidence gap below is a use of it")
    } else {
        format!(
            "{}; the list may be incomplete",
            answered_verdict(name, answer)
        )
    }
}
