//! The text of `match` for a person. Each match is one line, and each of its captures is one
//! indented line below it. The words are a contract: a script may read them, so each line keeps
//! its shape.

use std::fmt::Write as _;

use code_contract::{MatchAnswer, MatchOutcome, MatchRefusal};

/// The text of one `match` outcome. Every ending writes its own line, so an empty answer and an
/// answer that could not be made are told apart.
pub(crate) fn matched(outcome: &MatchOutcome) -> String {
    match outcome {
        MatchOutcome::Answered { value, .. } => answer(value, None),
        MatchOutcome::Incomplete { value, coverage } => answer(value, Some(coverage.gaps())),
        MatchOutcome::Refused { refusal } => format!("refused: {}", refusal_text(refusal)),
        MatchOutcome::Unavailable { missing } => missing.to_string(),
        MatchOutcome::Cancelled {} => "cancelled".to_owned(),
    }
}

fn answer(value: &MatchAnswer, gaps: Option<&[code_contract::Gap]>) -> String {
    let mut out = format!(
        "matches: {} in {} searched files\n",
        value.matches.len(),
        value.searched.len()
    );
    for found in &value.matches {
        let start = found.span.start();
        let _ = writeln!(
            out,
            "{}:{}:{}: {}",
            found.span.file(),
            start.line,
            start.column,
            found.line
        );
        found.captures.iter().for_each(|capture| {
            let _ = write!(out, "  ${} = {}", capture.name.as_str(), capture.text);
            if let Some(module) = &capture.module {
                let _ = write!(out, " from {}", module.as_str());
            }
            out.push('\n');
        });
    }
    for gap in gaps.unwrap_or_default() {
        let _ = writeln!(out, "gap: {gap}");
    }
    out.trim_end().to_owned()
}

fn refusal_text(refusal: &MatchRefusal) -> String {
    match refusal {
        MatchRefusal::InvalidPattern { reason }
        | MatchRefusal::WorkspaceNotRead { reason }
        | MatchRefusal::ScopeNotRead { reason, .. } => reason.clone(),
    }
}
