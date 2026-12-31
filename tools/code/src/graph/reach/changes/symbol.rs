//! A changed symbol, read by `refs`: its declarations, and the first place in each other file that
//! refers to it or implements it. Compiler and syntax gaps carry through to reach. The outer query
//! reads framework evidence once for every affected file.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use code_contract::{
    ChangedDeclaration, DeclarationChange, EvidenceSource, Origin, Reached, ReachedVia, RefsAnswer, Selector, SymbolName,
    Verdict, WorkspacePath,
};

use super::{Changes, Start};
use crate::Code;
use crate::answer::chain;
use crate::graph::source;
use crate::question::Ending;
use crate::workspace::Sources;

/// The changed symbol that a reach names: `refs` of its declaration, read as the change.
pub(super) fn read(
    code: &Code,
    file: &WorkspacePath,
    name: &SymbolName,
    line: Option<NonZeroU32>,
    depth: code_contract::ReachDepth,
    sources: &mut Sources,
    stop: &dyn Fn() -> bool,
) -> Result<Changes, Ending> {
    let target = Selector::Symbol { file: file.clone(), name: name.clone(), line };
    let (answer, _, gaps) = chain::one_level(code.reach_seed(&target, depth, stop))?;
    if !sources.contains_key(file) {
        let read = source(code.workspace(), file)?;
        sources.insert(file.clone(), read);
    }
    Ok(Changes {
        files: BTreeSet::from([file.clone()]),
        declarations: declarations(&answer),
        gaps,
        limits: answer.limits.clone(),
        start: Start::Symbol { referring: referring(&answer, file) },
        previous: None,
    })
}

/// Each declaration of the symbol, as a selected declaration of the change.
fn declarations(answer: &RefsAnswer) -> Vec<ChangedDeclaration> {
    let origin = Origin { source: EvidenceSource::LanguageProvider, program: answer.provider.clone() };
    answer
        .symbol
        .declarations()
        .iter()
        .map(|declaration| ChangedDeclaration {
            name: answer.symbol.name().clone(),
            declaration: declaration.clone(),
            change: DeclarationChange::Selected {},
            origin: origin.clone(),
        })
        .collect()
}

/// A compiler-linked implementation or override is a change dependency even
/// when it is not a use. Keep the earliest witness across all three lists.
fn referring(answer: &RefsAnswer, changed: &WorkspacePath) -> Vec<Reached> {
    let related = answer
        .others
        .iter()
        .filter(|site| matches!(site.verdict, Verdict::RelatedDeclaration {}))
        .map(|site| &site.span);
    let places = answer
        .references
        .iter()
        .map(|reference| &reference.span)
        .chain(
            answer
                .implementations
                .iter()
                .map(|declaration| &declaration.span),
        )
        .chain(related);
    let mut first = BTreeMap::new();
    for at in places.filter(|at| at.file() != changed) {
        let witness = first.entry(at.file()).or_insert(at);
        if at.start() < witness.start() {
            *witness = at;
        }
    }
    first
        .into_values()
        .map(|at| Reached { via: ReachedVia::Reference { at: at.clone() }, depth: NonZeroU32::MIN, before: false })
        .collect()
}
