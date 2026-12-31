//! The text of one `uses`: the references out of the symbol or the file, and each resolved target.

use code_contract::{CodeSymbol, Gap, OutgoingReference, ShownDeclaration, UsedSymbol, UsesAnswer};

use super::chain::tree;
use super::closing::{closing, next};
use super::evidence::with_coverage;
use super::lines::{Targets, line, section};
use super::roles::usage_words;

/// The text of one `uses`, retaining each source reference and every resolved target.
pub(crate) fn uses(outcome: &code_contract::UsesSymbolOutcome) -> String {
    with_coverage(outcome, uses_evidence)
}

fn uses_evidence(value: &UsesAnswer, gaps: &[Gap], kind: &str, population: u32) -> String {
    let mut text = format!(
        "{kind}: {} outgoing references · {population} identifiers in the population\n",
        value.uses.len()
    );
    let about = crate::cli::declared::about;
    section(
        &mut text,
        "symbol:",
        value
            .shown
            .iter()
            .map(|d| format!("  {}  {}", d.span, about(d))),
    );
    if let Some(chain) = &value.chain {
        tree(&mut text, "callees", chain);
    } else {
        outgoing_references(&mut text, value);
        let binds = value
            .not_references
            .iter()
            .map(|span| span.start().to_string())
            .collect::<Vec<_>>();
        if !binds.is_empty() {
            line(
                &mut text,
                &format!("not outgoing references: {}", binds.join(" · ")),
            );
        }
    }
    closing(&mut text, gaps, None, &value.limits, &[&value.provider]);
    next(&mut text, &value.next);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

/// The targets by where they are declared: elsewhere in the workspace, outside it, or inside
/// the symbol that was asked.
#[derive(Default)]
struct Grouped {
    workspace: Targets,
    external: Targets,
    within: Targets,
}

impl Grouped {
    fn of(&mut self, target: &UsedSymbol, shown: &[ShownDeclaration]) -> &mut Targets {
        match target {
            UsedSymbol::External {} => &mut self.external,
            UsedSymbol::Workspace { symbol } if declared_within(symbol, shown) => &mut self.within,
            UsedSymbol::Workspace { .. } | UsedSymbol::WorkspaceTarget { .. } => &mut self.workspace,
        }
    }
}

/// What the symbol uses, by where the target is declared. A target is listed once with each
/// place that refers to it, so a parameter read five times is one line, and what the symbol
/// reaches in the rest of the workspace comes first.
fn outgoing_references(text: &mut String, value: &UsesAnswer) {
    let mut grouped = Grouped::default();
    for outgoing in &value.uses {
        let usage = usage_words(&outgoing.reference);
        let at = outgoing.reference.span.start().to_string();
        for target in &outgoing.targets {
            grouped
                .of(target, &value.shown)
                .add(target_words(outgoing, target, &usage), at.clone());
        }
    }
    section(text, "uses in the workspace:", grouped.workspace.lines());
    section(text, "external, not inspected:", grouped.external.lines());
    section(
        text,
        "its own parameters and locals:",
        grouped.within.lines(),
    );
}

/// One target with the usage that reaches it: an external one by the spelling at the reference.
fn target_words(outgoing: &OutgoingReference, target: &UsedSymbol, usage: &str) -> String {
    match target {
        UsedSymbol::External {} => format!("{}  {usage}", outgoing.spelling),
        UsedSymbol::WorkspaceTarget { .. } => format!("{}  {target}  {usage}", outgoing.spelling),
        UsedSymbol::Workspace { .. } => format!("{target}  {usage}"),
    }
}

/// Whether every declaration of a target lies inside the lines of the symbol that was asked.
fn declared_within(target: &CodeSymbol, shown: &[ShownDeclaration]) -> bool {
    target.declarations().iter().all(|declaration| {
        let at = declaration.span.start().line;
        shown
            .iter()
            .any(|own| own.span.file() == declaration.span.file() && (own.lines.first..=own.lines.last).contains(&at))
    })
}

#[cfg(test)]
mod tests {
    use super::Targets;

    #[test]
    fn a_target_is_listed_once_in_the_order_of_first_use_with_every_place() {
        let mut targets = Targets::default();
        for (target, at) in [
            ("parse  src/a.rs:3:4  call", "10:5"),
            ("limit  src/a.rs:1:7  use", "11:9"),
            ("parse  src/a.rs:3:4  call", "14:5"),
        ] {
            targets.add(target.to_owned(), at.to_owned());
        }
        assert_eq!(
            targets.lines().collect::<Vec<_>>(),
            [
                "  parse  src/a.rs:3:4  call at 10:5 · 14:5",
                "  limit  src/a.rs:1:7  use at 11:9"
            ]
        );
        assert_eq!(Targets::default().lines().count(), 0);
    }
}
