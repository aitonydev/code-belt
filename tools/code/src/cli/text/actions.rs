use ait_core::Outcome;
use code_contract::{ChangeActionListOutcome, ListedAction};

use super::change::gap_section;
use super::lines::{line, without_answer};

pub(crate) fn change_action_list(outcome: &ChangeActionListOutcome) -> String {
    match outcome {
        Outcome::Answered { value, .. } => listed(&value.actions, &value.provider.name),
        Outcome::Incomplete { value, coverage } => {
            format!(
                "{}\n{}",
                listed(&value.actions, &value.provider.name),
                gaps(coverage.gaps())
            )
        }
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => without_answer(outcome),
    }
}

fn listed(actions: &[ListedAction], provider: &str) -> String {
    let mut text = String::new();
    if actions.is_empty() {
        line(&mut text, "no actions offered");
    } else {
        line(&mut text, "actions offered:");
        for action in actions {
            line(
                &mut text,
                &format!(
                    "  {}  {} [{}]{}{}",
                    action.name,
                    action.title,
                    action.kind.as_deref().unwrap_or("unclassified"),
                    if action.has_edit { " edit" } else { "" },
                    if action.has_command { " command" } else { "" },
                ),
            );
        }
    }
    line(&mut text, &format!("provider: {provider}"));
    text.trim_end().to_owned()
}

fn gaps(gaps: &[code_contract::ChangeGap]) -> String {
    let mut text = String::new();
    gap_section(&mut text, gaps);
    text.trim_end().to_owned()
}
