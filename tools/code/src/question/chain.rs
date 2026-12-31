//! The chain of `refs`: the callers of a symbol, level after level. The first level is the one-level
//! answer of the symbol with the usage `call`; each later level asks that same answer of each caller.

use std::num::NonZeroU32;

use ait_core::Outcome;
use code_contract::{ChainNode, Reference, Refs, RefsAnswer, RefsSymbolOutcome, SymbolKind, Usage};

use crate::answer::chain::{self, Call, Step, Walked, declared};
use crate::provider::LOAD_BOUND;
use crate::{Code, Ending, Phases, answer_failed, settled};

impl Code {
    /// The callers of a symbol, outwards, for `depth` levels. The answer of the symbol keeps its
    /// references, and gets its chain beside them.
    pub(crate) fn refs_chain(
        &self,
        request: &Refs,
        depth: NonZeroU32,
        stop: &dyn Fn() -> bool,
        phases: &mut Phases,
    ) -> RefsSymbolOutcome {
        let one = Refs { expect: request.expect, target: request.target.clone(), usage: request.usage, depth: None };
        let (mut value, population, gaps) = match chain::one_level(self.timed(&one, stop, LOAD_BOUND, phases)) {
            Ok(parts) => parts,
            Err(ending) => return settled(Err(ending)),
        };
        let Some(root) = declared(&value.symbol) else {
            return settled(Err(answer_failed(
                "the symbol has no declaration to start a chain from".to_owned(),
            )));
        };
        let first = Step { calls: callers_of(&value.references), gaps };
        let walked = chain::walk(&root, first, depth, |node, level| {
            self.ask_caller(node, level, stop, phases)
        });
        settled(walked.map(|Walked { chain, gaps }| {
            value.chain = Some(chain);
            Outcome::settle(value, population, gaps)
        }))
    }

    /// The question of one caller of a chain: the one-level answer of the declaration, with the usage
    /// `call`, read as the calls that link to it.
    fn ask_caller(
        &self,
        node: &ChainNode,
        level: NonZeroU32,
        stop: &dyn Fn() -> bool,
        phases: &mut Phases,
    ) -> Result<Step, Ending> {
        let Some(target) = chain::selector(node) else {
            return Ok(Step::default());
        };
        let request = Refs { expect: None, target, usage: Some(Usage::Call), depth: None };
        let outcome = Ok(self.timed(&request, stop, LOAD_BOUND, phases));
        chain::step(level, node, outcome, |answer: &RefsAnswer| {
            callers_of(&answer.references)
        })
    }
}

/// The calls that the references of an answer make: each reference, linked to the declaration that
/// holds it. A reference at the top level of its file, or in a declaration that is no function,
/// links to the module of its file.
fn callers_of(references: &[Reference]) -> Vec<Call> {
    references
        .iter()
        .map(|reference| {
            let file = reference.span.file().clone();
            let to = match &reference.holder {
                Some(holder)
                    if matches!(
                        holder.kind,
                        SymbolKind::Function | SymbolKind::Method | SymbolKind::Getter | SymbolKind::Setter
                    ) =>
                {
                    ChainNode::Declaration { file, name: holder.name.clone(), line: holder.lines.first }
                }
                _ => ChainNode::Module { file },
            };
            Call { to, site: reference.span.clone() }
        })
        .collect()
}
