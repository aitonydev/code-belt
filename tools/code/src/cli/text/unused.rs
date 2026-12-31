//! The text of one `unused`: the declarations that nothing refers to, under one heading for each file.

use std::path::Path;

use ait_cli::count_noun as count;
use ait_core::Outcome;
use code_contract::{Provider, Unused, UnusedDeclaration, UnusedOutcome};

use super::closing::closing;
use super::lines::{line, without_answer};
use super::places::places;
use super::section;

/// The text of one `unused`: the declarations that nothing refers to, under one heading for
/// each file, then the gaps, the limits, the providers and the snapshot.
pub(crate) fn unused(workspace: &Path, request: &Unused, outcome: &UnusedOutcome) -> String {
    let (value, population, status, gaps) = match outcome {
        Outcome::Answered { value, coverage } => (value, coverage.population, "answered", &[][..]),
        Outcome::Incomplete { value, coverage } => (value, coverage.population(), "incomplete", coverage.gaps()),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => {
            return without_answer(outcome);
        }
    };
    let mut text = format!(
        "{status}: {} · {} · {} · {}\n",
        count(value.unused.len(), "unused declaration"),
        count(value.unused_files.len(), "unused file"),
        count(population, "file"),
        if gaps.is_empty() {
            "all examined".to_owned()
        } else {
            count(gaps.len(), "evidence gap")
        },
    );
    let scope = request
        .scope
        .as_ref()
        .map_or("entire workspace", code_contract::WorkspacePath::as_str);
    line(
        &mut text,
        &format!("scope: workspace {} · {scope}", workspace.display()),
    );
    declarations(&mut text, "unused declarations:", &value.unused);
    let undecided = "no known use, and a gap below keeps each undecided:";
    declarations(&mut text, undecided, &value.undecided);
    section(
        &mut text,
        "unused files:",
        value
            .unused_files
            .iter()
            .map(|file| format!("  {}  {}", file.file, file.origin)),
    );
    let providers: Vec<&Provider> = value.providers.iter().collect();
    closing(&mut text, gaps, None, &value.limits, &providers);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

fn declarations(text: &mut String, heading: &str, listed: &[UnusedDeclaration]) {
    let shown = |item: &UnusedDeclaration| Some(item.name.to_string());
    places(
        text,
        heading,
        listed.iter().map(|item| {
            (
                &item.declaration.span,
                shown(item),
                &item.declaration.line_text,
            )
        }),
    );
}
