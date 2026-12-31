//! The text of one `refs`: the symbol, the references grouped by role, the other occurrences, the
//! implementations and the closing lines.

use std::collections::BTreeMap;
use std::fmt::Write;

use ait_cli::count_noun as count;
use code_contract::{Gap, OtherOccurrence, RefsAnswer, RefsSymbolOutcome, Verdict, WorkspacePath};

use super::Asked;
use super::chain::tree;
use super::closing::{closing, next};
use super::evidence::with_coverage;
use super::lines::{line, section};
use super::places::places;
use super::roles::{COMPACT_FROM, references_by_role};

/// The text of one `refs`.
pub(crate) fn refs(asked: &Asked<'_>, outcome: &RefsSymbolOutcome) -> String {
    with_coverage(outcome, |answer, gaps, _, population| {
        render(asked, answer, gaps, population)
    })
}

pub(super) fn render(asked: &Asked<'_>, value: &RefsAnswer, gaps: &[Gap], population: u32) -> String {
    let mut text = String::new();
    let counted = count(value.references.len(), "reference");
    let others = count(value.others.len(), "other occurrence");
    let examined = count(population, "occurrence");
    let heading = if gaps.is_empty() {
        format!("answered: {counted} · {others} · {examined}, all examined")
    } else {
        let missing = count(gaps.len(), "evidence gap");
        format!("incomplete: {counted} · {others} · {missing} · {examined} in the population")
    };
    line(&mut text, &heading);
    body(&mut text, asked, value, gaps);
    // The host ends the output with one line ending.
    text.truncate(text.trim_end_matches('\n').len());
    text
}

const RELATED: &str = "related declaration: the compiler ties it to the symbol through an implementation or an override";
const COMPACT: &str = "unrelated occurrences by file, as line:column (use --json for source):";

/// The other occurrences. A common name can have hundreds of unrelated ones. They keep their place and
/// verdict, and only the declarations of the symbol and its family keep their source.
fn others(text: &mut String, others: &[OtherOccurrence]) {
    let unrelated = |other: &&OtherOccurrence| {
        matches!(
            other.verdict,
            Verdict::OtherSymbol { .. } | Verdict::NotCode {}
        )
    };
    let compact = others.len() >= COMPACT_FROM;
    places(
        text,
        "other occurrences:",
        others
            .iter()
            .filter(|other| !(compact && unrelated(other)))
            .map(|other| (&other.span, Some(note(&other.verdict)), &other.line_text)),
    );
    if compact {
        section(text, COMPACT, by_file(others.iter().filter(unrelated)));
    }
}

fn note(verdict: &Verdict) -> String {
    match verdict {
        Verdict::Declaration {} => "declaration".to_owned(),
        Verdict::RelatedDeclaration {} => RELATED.to_owned(),
        Verdict::OtherSymbol { declared_at: Some(at) } => format!("another symbol, declared at {at}"),
        Verdict::OtherSymbol { declared_at: None } => "another symbol".to_owned(),
        Verdict::NotCode {} => "not code".to_owned(),
    }
}

/// One line for each file: the places that are another symbol, then the places that are not code.
fn by_file<'a>(others: impl Iterator<Item = &'a OtherOccurrence>) -> impl Iterator<Item = String> {
    let mut files: BTreeMap<&WorkspacePath, [Vec<String>; 2]> = BTreeMap::new();
    for other in others {
        let [symbols, words] = files.entry(other.span.file()).or_default();
        let at = other.span.start().to_string();
        match other.verdict {
            Verdict::NotCode {} => words.push(at),
            _ => symbols.push(at),
        }
    }
    files.into_iter().map(|(file, [symbols, words])| {
        let kinds = [("another symbol", symbols), ("not code", words)];
        let said: Vec<_> = kinds
            .iter()
            .filter(|(_, places)| !places.is_empty())
            .map(|(kind, places)| format!("{kind} {}", places.join(", ")))
            .collect();
        format!("  {file}  {}", said.join(" · "))
    })
}

fn body(text: &mut String, asked: &Asked<'_>, answer: &RefsAnswer, gaps: &[Gap]) {
    symbol(text, answer);
    line(text, &scope(asked));
    // A client can clip a long answer before the reader reaches a warning at the end.
    let wide = answer.references.len() >= COMPACT_FROM || answer.others.len() >= COMPACT_FROM;
    let qualifications = |out: &mut String| closing(out, gaps, Some(answer), &answer.limits, &[&answer.provider]);
    if wide {
        qualifications(text);
    }
    match &answer.chain {
        Some(chain) => tree(text, "callers", chain),
        None => references_by_role(text, answer, gaps),
    }
    others(text, &answer.others);
    places(
        text,
        "implementations:",
        answer
            .implementations
            .iter()
            .map(|declaration| (&declaration.span, None, &declaration.line_text)),
    );
    section(
        text,
        "framework uses:",
        answer
            .framework_uses
            .iter()
            .map(|used| format!("  {} uses {}", used.framework, used.file)),
    );
    if !wide {
        qualifications(text);
    }
    next(text, &answer.next);
}

/// The scope as it was asked. The workspace is printed also when a default filled it.
fn scope(asked: &Asked<'_>) -> String {
    let mut text = format!("scope: workspace {}", asked.workspace.display());
    if let Ok((file, name, declaration_line)) = asked.request.target.symbol() {
        let _ = write!(text, " · symbol {file}#{name}");
        if let Some(line) = declaration_line {
            let _ = write!(text, " · the declaration on line {line}");
        }
    }
    text
}

/// The symbol first, as `show` gives it (rule R4 of the approved answer): one line for each
/// declaration.
fn symbol(text: &mut String, answer: &RefsAnswer) {
    for declaration in &answer.shown {
        let about = crate::cli::declared::about(declaration);
        line(text, &format!("symbol: {}  {about}", declaration.span));
    }
    for registered in &answer.compiler_registrations {
        line(
            text,
            &format!(
                "compiler registration: {} at {} for {} ({}); activation unresolved",
                registered.kind, registered.attribute, registered.declaration, registered.origin
            ),
        );
    }
    for runnable in &answer.runnables {
        line(
            text,
            &format!(
                "runnable: {} at {} ({}, {})",
                runnable.label.as_str(),
                runnable.declaration,
                runnable.kind,
                runnable.origin
            ),
        );
    }
}
