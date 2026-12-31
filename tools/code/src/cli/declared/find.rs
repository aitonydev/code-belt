//! The text of `find`: one line for each declaration that spells a name, or for each definition of
//! the identifier at a place, with its place, kind, lines and head, or with its path and origin when
//! it lies outside the workspace; and the evidence gaps under their heading.

use ait_cli::count_noun as count;
use ait_core::Outcome;
use code_contract::{Definition, FindAnswer, FindOutcome, Found};

use super::about::about;
use super::show::write_meaning;
use crate::cli::text::{gap_lines, line, next, without_answer};

/// The text of one `find`.
pub(crate) fn find(outcome: &FindOutcome) -> String {
    let (value, gaps, first) = match outcome {
        Outcome::Answered { value, coverage } => (
            value,
            &[][..],
            format!("answered: {}", headline(value, coverage.population)),
        ),
        Outcome::Incomplete { value, coverage } => (
            value,
            coverage.gaps(),
            format!(
                "incomplete: {} · {}",
                headline(value, coverage.population()),
                count(coverage.gaps().len(), "evidence gap")
            ),
        ),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => {
            return without_answer(outcome);
        }
    };
    let mut text = String::new();
    line(&mut text, &first);
    entries(&mut text, value);
    gap_lines(&mut text, gaps);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

/// What the answer counts: the declarations of a name in the files examined, or the definitions
/// of a place among the places examined.
fn headline(value: &FindAnswer, population: u32) -> String {
    match value {
        FindAnswer::Names { found } => format!(
            "{} · {} examined",
            count(found.len(), "declaration"),
            count(population, "file")
        ),
        FindAnswer::Place { definitions } => format!(
            "{} · {} examined",
            count(definitions.len(), "definition"),
            count(population, "place")
        ),
    }
}

fn entries(text: &mut String, value: &FindAnswer) {
    match value {
        FindAnswer::Names { found } => declarations(text, found),
        FindAnswer::Place { definitions } => {
            line(
                text,
                "each definition: path#name · kind · lines · its head, a native target range, or an outside path with its origin",
            );
            for definition in definitions {
                line(text, &definition_line(definition));
            }
        }
    }
}

fn declarations(text: &mut String, found: &[Found]) {
    line(
        text,
        "each declaration: path#name · kind · lines · its head",
    );
    for found in found {
        let declaration = &found.declaration;
        line(
            text,
            &format!(
                "  {}#{}  {}",
                declaration.span.file(),
                found.name,
                about(declaration)
            ),
        );
        if let Some(meaning) = &found.meaning {
            write_meaning(text, &found.name, meaning);
        }
        if let Some(more) = &found.next {
            next(text, more);
        }
    }
}

fn definition_line(definition: &Definition) -> String {
    match definition {
        Definition::Workspace { found, .. } => format!(
            "  {}#{}  {}",
            found.declaration.span.file(),
            found.name,
            about(&found.declaration)
        ),
        Definition::WorkspaceTarget { origin, range } => {
            format!("  {range}  native target without a named declaration · {origin}")
        }
        Definition::Outside { origin, path } => {
            format!("  {path}  outside the workspace · {origin}")
        }
    }
}
