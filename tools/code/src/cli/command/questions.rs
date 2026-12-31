//! The questions of the command line. Each question, asked in its opened workspace, becomes the
//! settled call that the host reads. The command line, a request on standard input and `code-belt serve`
//! all end here, so they give the same outcome.

use std::path::{Path, PathBuf};

use crate::{Admission, Code, SessionPolicy};
use ait_cli::{Call, Settled};
use ait_core::Outcome;
use code_contract::{
    CanDeleteMany, CanDeleteOutcome, CanDeleteRefusal, Find, Match, MatchOutcome, MatchRefusal, Probe, Reach, Refs,
    RefsSymbolOutcome, Refusal, Show, Unused, Uses,
};

use super::expectation;
use crate::cli::{declared, text};

/// Admits the workspace folder of one question, with the language server that the caller asked
/// for: one for this question, or kept for every caller. A folder that cannot be read is refused.
pub(crate) fn admit(workspace: PathBuf, sessions: SessionPolicy) -> Result<Code, Refusal> {
    Code::open(&Admission { workspace, sessions })
}

/// The outcome of one question in an opened workspace, or the refusal of the workspace.
pub(super) fn in_workspace<A, G>(
    opened: &Result<Code, Refusal>,
    ask: impl FnOnce(&Code) -> Outcome<A, G, Refusal>,
) -> Outcome<A, G, Refusal> {
    match opened {
        Ok(code) => ask(code),
        Err(refusal) => Outcome::Refused { refusal: refusal.clone() },
    }
}

/// One `find` in an opened workspace. The command line, a request and `code-belt serve` end here.
pub(crate) fn settle_find(call: &Call, request: &Find, opened: &Result<Code, Refusal>) -> Settled {
    let (Find::Name { expect, .. } | Find::Place { expect, .. }) = request;
    expectation::question(
        call,
        *expect,
        opened,
        |code, stop| code.find(request, stop),
        expectation::no_findings,
        |_, outcome| declared::find(outcome),
    )
}

/// One `show` in an opened workspace. The command line, a request and `code-belt serve` end here.
pub(crate) fn settle_show(call: &Call, request: &Show, opened: &Result<Code, Refusal>) -> Settled {
    let outcome = in_workspace(opened, |code| code.show(request));
    call.settle(&outcome, declared::show)
}

/// One question, from its request to the settled call. The command line and `code-belt serve` both
/// end here, so the two give the same outcome.
pub(crate) fn reply(
    call: &Call,
    request: &Refs,
    opened: &Result<Code, Refusal>,
    given: &Path,
    asks_about_deletion: bool,
) -> Settled {
    let asks_about_deletion = asks_about_deletion || request.expect.is_some();
    let stop = || call.cancelled().is_cancelled();
    let file_answer = asks_about_deletion
        .then_some(opened)
        .and_then(|opened| opened.as_ref().ok())
        .and_then(|code| code.can_delete_file(request, stop));
    if let Some(outcome) = file_answer {
        return expectation::list(
            call,
            Some(code_contract::ListExpectation::None),
            &outcome,
            code_contract::FileAnswer::nothing_depends_on_the_target,
            text::can_delete_file,
        );
    }
    let format_answer = (!asks_about_deletion)
        .then_some(opened)
        .and_then(|opened| opened.as_ref().ok())
        .and_then(|code| {
            code.format_refs(request, stop)
                .or_else(|| code.module_refs(request, stop))
        });
    if let Some(outcome) = format_answer {
        return call.settle(&outcome, text::format_evidence);
    }
    let outcome: RefsSymbolOutcome = in_workspace(opened, |code| {
        if asks_about_deletion {
            code.can_delete_one(request, || call.cancelled().is_cancelled())
        } else {
            code.refs(request, || call.cancelled().is_cancelled())
        }
    });
    let workspace = opened.as_ref().map_or(given, Code::workspace);
    let asked = text::Asked { workspace, request };
    if asks_about_deletion {
        settle_deletion(call, &outcome, &asked)
    } else {
        call.settle(&outcome, |outcome| text::refs(&asked, outcome))
    }
}

fn settle_deletion(call: &Call, outcome: &RefsSymbolOutcome, asked: &text::Asked<'_>) -> Settled {
    if let Outcome::Answered { value, .. } | Outcome::Incomplete { value, .. } = outcome
        && let Some(at) = &value.unfiltered_dependency
    {
        return call.settle_expecting(outcome, expectation::deletable, |outcome| {
            let verdict = if matches!(outcome, Outcome::Answered { .. }) {
                "no"
            } else {
                "incomplete"
            };
            format!(
                "{verdict}: a dependency at {at} falls outside the requested usage\n{}",
                text::refs(asked, outcome)
            )
        });
    }
    expectation::list(
        call,
        Some(code_contract::ListExpectation::None),
        outcome,
        expectation::deletable,
        |outcome| text::can_delete(asked, outcome),
    )
}

pub(crate) fn settle_uses(call: &Call, request: &Uses, opened: &Result<Code, Refusal>) -> Settled {
    let stop = || call.cancelled().is_cancelled();
    if let Ok(code) = opened
        && let Some(outcome) = code
            .format_uses(request, stop)
            .or_else(|| code.module_uses(request, stop))
    {
        return expectation::list(
            call,
            request.expect,
            &outcome,
            code_contract::FileAnswer::nothing_depends_on_the_target,
            text::format_evidence,
        );
    }
    expectation::question(
        call,
        request.expect,
        opened,
        |code, stop| code.uses(request, stop),
        expectation::no_uses,
        |_, outcome| text::uses(outcome),
    )
}

/// One `can-delete-many` in an opened workspace. The command line, a request and `code-belt serve` end
/// here. A workspace that cannot be opened refuses the whole request, before any target is asked.
pub(crate) fn settle_can_delete_many(call: &Call, request: &CanDeleteMany, opened: &Result<Code, Refusal>) -> Settled {
    let outcome: CanDeleteOutcome = match opened {
        Ok(code) => code.can_delete_many(request, || call.cancelled().is_cancelled()),
        Err(refusal) => Outcome::Refused { refusal: CanDeleteRefusal::Workspace { refusal: refusal.clone() } },
    };
    call.settle(&outcome, text::can_delete_many)
}

/// One `unused` in an opened workspace. The command line, a request and `code-belt serve` end here.
pub(crate) fn settle_unused(call: &Call, request: &Unused, opened: &Result<Code, Refusal>) -> Settled {
    expectation::question(
        call,
        request.expect,
        opened,
        |code, stop| code.unused(request, stop),
        |value| value.unused.is_empty() && value.unused_files.is_empty(),
        |workspace, outcome| text::unused(workspace, request, outcome),
    )
}

/// One `match` in an opened workspace. The command line, a request and `code-belt serve` end here.
pub(crate) fn settle_match(call: &Call, request: &Match, opened: &Result<Code, Refusal>) -> Settled {
    let outcome = match opened {
        Ok(code) => code.match_pattern(request, || call.cancelled().is_cancelled()),
        Err(refusal) => MatchOutcome::Refused { refusal: MatchRefusal::WorkspaceNotRead { reason: format!("{refusal:?}") } },
    };
    expectation::matching(call, request.expect, &outcome)
}

/// One `probe` in an opened workspace. The command line and `code-belt serve` end here.
pub(crate) fn settle_probe(call: &Call, request: &Probe, opened: &Result<Code, Refusal>) -> Settled {
    expectation::question(
        call,
        request.expect,
        opened,
        |code, stop| code.probe(request, stop),
        |value| value.sites.is_empty(),
        |workspace, outcome| text::probe(workspace, request, outcome),
    )
}

/// One `reach` in an opened workspace. The command line, a request and `code-belt serve` end here.
pub(crate) fn settle_reach(call: &Call, request: &Reach, opened: &Result<Code, Refusal>) -> Settled {
    expectation::question(
        call,
        request.expect,
        opened,
        |code, stop| code.reach(request, stop),
        |value| value.reached.is_empty() && value.framework_uses.is_empty(),
        |_, outcome| text::reach(outcome),
    )
}
