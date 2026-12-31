//! The text of the evidence of a file: its module edges and format references, and of a name within a format.

use ait_cli::count_noun as count;
use ait_core::Outcome;
use code_contract::{FileOutcome, FileTarget, Gap};

use super::closing::limit_words;
use super::lines::{gap_lines, section, without_answer};

/// The text of incoming or outgoing format evidence.
pub(crate) fn format_evidence(outcome: &FileOutcome) -> String {
    with_coverage(outcome, file_evidence)
}

pub(crate) fn can_delete_file(outcome: &FileOutcome) -> String {
    with_coverage(outcome, file_verdict)
}

pub(super) fn file_verdict(value: &code_contract::FileAnswer, gaps: &[Gap], kind: &str, population: u32) -> String {
    let verdict = match (kind, value.nothing_depends_on_the_target()) {
        ("answered", true) => "yes",
        ("answered", false) => "no",
        (other, _) => other,
    };
    file_evidence(value, gaps, verdict, population)
}

fn file_evidence(value: &code_contract::FileAnswer, gaps: &[Gap], kind: &str, population: u32) -> String {
    let mut text = format!(
        "{kind}: {} · {} · {} · {population} files in the population\n  {}\n",
        count(value.module_edges.len(), "module edge"),
        count(value.format_references.len(), "format reference"),
        count(gaps.len(), "evidence gap"),
        format_target(&value.target),
    );
    section(
        &mut text,
        "module edges",
        value.module_edges.iter().map(crate::cli::graph::edge_line),
    );
    section(
        &mut text,
        "format references",
        value.format_references.iter().map(|reference| {
            format!(
                "  {} → {} [{}]",
                reference.from,
                format_target(&reference.to),
                reference.origin
            )
        }),
    );
    section(
        &mut text,
        "framework uses",
        value.framework_uses.iter().map(|used| {
            format!(
                "  {} reached by {} [{}]",
                used.file, used.framework, used.origin
            )
        }),
    );
    section(
        &mut text,
        "declaration uses",
        value.declaration_uses.iter().map(|used| {
            format!(
                "  {} ← {}:{}",
                used.declaration,
                used.from.file(),
                used.from.start()
            )
        }),
    );
    gap_lines(&mut text, gaps);
    section(
        &mut text,
        "limits",
        value
            .limits
            .iter()
            .map(|limit| format!("  {}", limit_words(limit))),
    );
    text.truncate(text.trim_end_matches('\n').len());
    text
}

pub(super) fn with_coverage<T>(
    outcome: &Outcome<T, Gap, code_contract::Refusal>,
    render: impl FnOnce(&T, &[Gap], &str, u32) -> String,
) -> String {
    let kind = outcome.kind().as_str();
    match outcome {
        Outcome::Answered { value, coverage } => render(value, &[], kind, coverage.population),
        Outcome::Incomplete { value, coverage } => render(value, coverage.gaps(), kind, coverage.population()),
        _ => without_answer(outcome),
    }
}

fn format_target(target: &FileTarget) -> String {
    match target {
        FileTarget::File { file } => file.to_string(),
        FileTarget::Anchor { file, anchor } => format!("{file}#{anchor}"),
        FileTarget::SqlColumn { file, table, name } => format!("{table}.{name} in {file}"),
        FileTarget::CssCustomProperty { file, name }
        | FileTarget::CssClass { file, name }
        | FileTarget::CssId { file, name }
        | FileTarget::CssKeyframes { file, name }
        | FileTarget::SqlTable { file, name } => {
            format!("{name} in {file}")
        }
    }
}
