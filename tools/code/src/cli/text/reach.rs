//! The text of one `reach`: the changed declarations, the files that depend on them, and the test
//! files that they reach. Then the gaps, the limits and the snapshot.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ait_cli::count_noun as count;
use ait_core::Outcome;
use code_contract::{
    DeclarationChange, Gap, LeftOut, LeftOutReason, ReachAnswer, ReachOutcome, Reached, ReachedVia, WorkspacePath,
};

use crate::cli::graph::edge_words;

use super::closing::closing;
use super::lines::{Targets, section, without_answer};
use super::places::places;

/// The text of one `reach`.
pub(crate) fn reach(outcome: &ReachOutcome) -> String {
    let Some((value, gaps, population)) = answer_parts(outcome) else {
        return without_answer(outcome);
    };
    let mut text = format!(
        "{}: {} · {} · {} · {} · {} in the population\n",
        outcome.kind().as_str(),
        count(value.changed.len(), "changed declaration"),
        count(value.reached.len(), "reached file"),
        count(value.tests.len(), "test file"),
        count(gaps.len(), "evidence gap"),
        count(population, "file"),
    );
    places(
        &mut text,
        "changed declarations:",
        value.changed.iter().map(|changed| {
            (
                &changed.declaration.span,
                Some(format!(
                    "{} [{}]",
                    changed.name,
                    change_words(&changed.change)
                )),
                &changed.declaration.line_text,
            )
        }),
    );
    affected(&mut text, value);
    if let Some(closure) = &value.closure {
        let _ = writeln!(
            text,
            "  Cargo features {}",
            closure.configuration.cargo_features
        );
    }
    closing(&mut text, gaps, None, &value.basis.limits, &[]);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

fn affected(text: &mut String, value: &ReachAnswer) {
    section(
        text,
        &reached_heading(&value.reached),
        reached_lines(&value.reached),
    );
    section(text, "framework uses:", framework_lines(value));
    section(text, "tests, the nearest first:", test_lines(value));
    section(text, "left out:", left_out_lines(&value.left_out));
}

/// The heading of the reached files, which names each program that found an edge once.
fn reached_heading(reached: &[Reached]) -> String {
    let origins: BTreeSet<String> = reached
        .iter()
        .filter_map(|reached| match &reached.via {
            ReachedVia::Edge(edge) => Some(edge.origin.to_string()),
            ReachedVia::Reference { .. } => None,
        })
        .collect();
    if origins.is_empty() {
        return "reached files:".to_owned();
    }
    let origins: Vec<String> = origins.into_iter().collect();
    format!("reached files, from the {}:", origins.join(" and "))
}

/// One line for all the files that reach the change at one depth, in one way and through one file.
fn reached_lines(reached: &[Reached]) -> Vec<String> {
    let mut targets = Targets::default();
    for (way, at) in reached.iter().map(way_and_place) {
        targets.add(way, at);
    }
    targets.lines().collect()
}

/// How far and in what way a file reaches the change, and where it says so.
fn way_and_place(reached: &Reached) -> (String, String) {
    let side = if reached.before {
        " (before change)"
    } else {
        ""
    };
    let (way, at) = match &reached.via {
        ReachedVia::Edge(edge) => (
            format!("{} {}", edge_words(edge.kind), edge.to),
            edge.from.to_string(),
        ),
        ReachedVia::Reference { at } => ("refers to the changed symbol".to_owned(), at.to_string()),
    };
    (format!("depth {}{side}  {way}", reached.depth), at)
}

/// One line for each framework: how many of the listed tests it runs, and its other files by name.
fn framework_lines(value: &ReachAnswer) -> Vec<String> {
    let mut by_framework: BTreeMap<String, (usize, Vec<&WorkspacePath>)> = BTreeMap::new();
    if value.framework_uses.is_empty() {
        return Vec::new();
    }
    let test_files: BTreeSet<_> = value.tests.iter().collect();
    for used in &value.framework_uses {
        let (tests, others) = by_framework
            .entry(format!("{} [{}]", used.framework, used.origin))
            .or_default();
        if test_files.contains(&used.file) {
            *tests += 1;
        } else {
            others.push(&used.file);
        }
    }
    by_framework
        .into_iter()
        .map(|(framework, (tests, others))| {
            let tests = (tests > 0).then(|| format!("{} below", count(tests, "test file")));
            let named = others.into_iter().map(ToString::to_string);
            let files: Vec<String> = tests.into_iter().chain(named).collect();
            format!("  {framework} reaches {}", files.join(" · "))
        })
        .collect()
}

/// The tests that changed or refer to the change themselves, then one line for each further depth.
fn test_lines(value: &ReachAnswer) -> Vec<String> {
    let depths: BTreeMap<&WorkspacePath, u32> = value
        .reached
        .iter()
        .map(|reached| (reached.via.file(), reached.depth.get()))
        .collect();
    let mut by_depth: BTreeMap<u32, Vec<&str>> = BTreeMap::new();
    for test in &value.tests {
        let depth = depths.get(test).copied().unwrap_or(0);
        by_depth.entry(depth).or_default().push(test.as_str());
    }
    by_depth
        .into_iter()
        .map(|(depth, tests)| match depth {
            0 => format!("  changed  {}", tests.join(" · ")),
            _ => format!("  depth {depth}  {}", tests.join(" · ")),
        })
        .collect()
}

/// The files that the answer leaves out, grouped by reason, each group with its count.
fn left_out_lines(left_out: &[LeftOut]) -> Vec<String> {
    let reasons = [
        (
            LeftOutReason::NotCompiled,
            "not compiled by any Cargo target, and unchanged",
        ),
        (
            LeftOutReason::OtherLanguage,
            "another language than the change",
        ),
    ];
    let mut lines = Vec::new();
    for (reason, why) in reasons {
        let files: Vec<_> = left_out
            .iter()
            .filter(|left| left.reason == reason)
            .collect();
        if files.is_empty() {
            continue;
        }
        lines.push(format!("  {}: {why}", count(files.len(), "file")));
        lines.extend(files.iter().map(|left| format!("    {}", left.file)));
    }
    lines
}

/// The answer, its gaps and its population, for an outcome that answers. `None` for an outcome
/// with no answer, which is written as it is.
fn answer_parts(outcome: &ReachOutcome) -> Option<(&ReachAnswer, &[Gap], u32)> {
    match outcome {
        Outcome::Answered { value, coverage } => Some((value, &[][..], coverage.population)),
        Outcome::Incomplete { value, coverage } => Some((value, coverage.gaps(), coverage.population())),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => None,
    }
}

/// How one declaration changed, with the name it had when the change moved or renamed it.
fn change_words(change: &DeclarationChange) -> String {
    match change {
        DeclarationChange::Selected {} => "selected".to_owned(),
        DeclarationChange::Added {} => "added".to_owned(),
        DeclarationChange::Removed {} => "removed".to_owned(),
        DeclarationChange::SignatureChanged {} => "signature changed".to_owned(),
        DeclarationChange::BodyChanged {} => "body changed".to_owned(),
        DeclarationChange::VisibilityChanged {} => "visibility changed".to_owned(),
        DeclarationChange::Renamed { from } => format!("renamed from {from}"),
        DeclarationChange::Moved { from } => format!("moved from {from}"),
    }
}
