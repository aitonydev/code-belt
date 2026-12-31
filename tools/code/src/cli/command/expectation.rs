//! Complete live lists use the host's expectation settlement on every surface.

use ait_cli::{Call, Settled};
use ait_core::Outcome;
use code_contract::{FindAnswer, ListExpectation, MatchOutcome, MatchRefusal, Refusal, UsesAnswer};
use serde::Serialize;

pub(super) fn question<T: Serialize, G: Serialize>(
    call: &Call,
    expect: Option<ListExpectation>,
    opened: &Result<crate::Code, Refusal>,
    ask: impl FnOnce(&crate::Code, &dyn Fn() -> bool) -> Outcome<T, G, Refusal>,
    empty: impl FnOnce(&T) -> bool,
    text: impl FnOnce(&std::path::Path, &Outcome<T, G, Refusal>) -> String,
) -> Settled {
    let stop = || call.cancelled().is_cancelled();
    let outcome = super::questions::in_workspace(opened, |code| ask(code, &stop));
    list(call, expect, &outcome, empty, |outcome| match opened {
        Ok(code) => text(code.workspace(), outcome),
        Err(refusal) => format!("refused: {refusal}"),
    })
}

pub(super) fn list<T: Serialize, G: Serialize>(
    call: &Call,
    expect: Option<ListExpectation>,
    outcome: &Outcome<T, G, Refusal>,
    empty: impl FnOnce(&T) -> bool,
    text: impl FnOnce(&Outcome<T, G, Refusal>) -> String,
) -> Settled {
    settle(call, expect, outcome, empty, text, || {
        Refusal::WorkspaceNotRead { reason: "no supported input was examined for this list question".to_owned() }
    })
}

pub(super) fn matching(call: &Call, expect: Option<ListExpectation>, outcome: &MatchOutcome) -> Settled {
    settle(
        call,
        expect,
        outcome,
        |value| value.matches.is_empty(),
        crate::cli::matching::matched,
        || MatchRefusal::WorkspaceNotRead { reason: "no supported input was examined for this list question".to_owned() },
    )
}

fn settle<T: Serialize, G: Serialize, R: Serialize>(
    call: &Call,
    expect: Option<ListExpectation>,
    outcome: &Outcome<T, G, R>,
    empty: impl FnOnce(&T) -> bool,
    text: impl FnOnce(&Outcome<T, G, R>) -> String,
    unread: impl FnOnce() -> R,
) -> Settled {
    let Some(ListExpectation::None) = expect else {
        return call.settle(outcome, text);
    };
    if matches!(outcome, Outcome::Answered { coverage, .. } if coverage.population == 0) {
        return call.settle(&Outcome::Refused { refusal: unread() }, text);
    }
    call.settle_expecting(outcome, empty, text)
}

pub(super) const fn no_findings(answer: &FindAnswer) -> bool {
    match answer {
        FindAnswer::Names { found } => found.is_empty(),
        FindAnswer::Place { definitions } => definitions.is_empty(),
    }
}

pub(super) fn no_uses(answer: &UsesAnswer) -> bool {
    answer.uses.is_empty()
        && answer
            .chain
            .as_ref()
            .is_none_or(|chain| chain.levels.iter().all(|level| level.links.is_empty()))
}

pub(super) fn deletable(answer: &code_contract::RefsAnswer) -> bool {
    answer.nothing_depends_on_the_symbol()
        && answer.shared_with().is_none()
        && answer
            .chain
            .as_ref()
            .is_none_or(|chain| chain.levels.iter().all(|level| level.links.is_empty()))
}
