//! The chain of `uses`: the callees of a symbol, level after level. The first level is the one-level
//! answer of the symbol with the usage `call`; each later level asks that same answer of each callee.

use std::num::NonZeroU32;
use std::time::Duration;

use ait_core::Outcome;
use code_contract::{ChainNode, Gap, OutgoingReference, Usage, UsedSymbol, Uses, UsesAnswer, UsesSymbolOutcome};

use crate::Ending;
use crate::answer::chain::{self, Call, Step, Walked, declared};
use crate::{Code, answer_failed};

impl Code {
    /// The callees of a symbol, outwards, for `depth` levels. The answer of the symbol keeps its
    /// outgoing references, and gets its chain beside them.
    pub(super) fn uses_chain(
        &self,
        request: &Uses,
        depth: NonZeroU32,
        load_bound: Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<UsesSymbolOutcome, Ending> {
        let one = Uses { expect: None, target: request.target.clone(), usage: Some(Usage::Call), depth: None };
        let (mut value, population, gaps) = chain::one_level(self.uses_within(&one, load_bound, stop)?)?;
        let root = declared(&value.symbol)
            .ok_or_else(|| answer_failed("the symbol has no declaration to start a chain from".to_owned()))?;
        let first = Step {
            calls: calls_of(&value.uses),
            gaps: gaps
                .into_iter()
                .chain(unnamed_callees(&value.uses))
                .collect(),
        };
        let Walked { chain, gaps } = chain::walk(&root, first, depth, |node, level| {
            self.ask_callees(node, level, load_bound, stop)
        })?;
        value.chain = Some(chain);
        Ok(Outcome::settle(value, population, gaps))
    }

    /// The question of one callee of a chain: the one-level answer of the declaration, with the usage
    /// `call`, read as the calls that it makes.
    fn ask_callees(
        &self,
        node: &ChainNode,
        level: NonZeroU32,
        load_bound: Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<Step, Ending> {
        let Some(target) = chain::selector(node) else {
            return Ok(Step::default());
        };
        let request = Uses { expect: None, target, usage: Some(Usage::Call), depth: None };
        let outcome = self.uses_within(&request, load_bound, stop);
        let gaps = match &outcome {
            Ok(Outcome::Answered { value, .. } | Outcome::Incomplete { value, .. }) => unnamed_callees(&value.uses),
            _ => Vec::new(),
        };
        let mut answered = chain::step(level, node, outcome, |answer: &UsesAnswer| {
            calls_of(&answer.uses)
        })?;
        answered.gaps.extend(gaps);
        Ok(answered)
    }
}

/// The calls that the outgoing references of an answer make: each target of a reference, linked to
/// the place of the reference. A callee outside the workspace is a leaf, named as it is spelled.
fn calls_of(uses: &[OutgoingReference]) -> Vec<Call> {
    uses.iter()
        .flat_map(|outgoing| {
            outgoing.targets.iter().filter_map(move |target| {
                let to = match target {
                    UsedSymbol::Workspace { symbol } => declared(symbol)?,
                    UsedSymbol::WorkspaceTarget { .. } => return None,
                    UsedSymbol::External {} => ChainNode::External { spelling: outgoing.spelling.clone() },
                };
                Some(Call { to, site: outgoing.reference.span.clone() })
            })
        })
        .collect()
}

/// A native range does not supply the declaration selector required by the next chain step.
fn unnamed_callees(uses: &[OutgoingReference]) -> Vec<Gap> {
    uses.iter()
        .filter(|outgoing| {
            outgoing
                .targets
                .iter()
                .any(|target| matches!(target, UsedSymbol::WorkspaceTarget { .. }))
        })
        .map(|outgoing| {
            crate::answer::no_verdict(
                outgoing.reference.span.file().clone(),
                vec![outgoing.reference.span.start()],
                "the native callee target has no named declaration to walk".to_owned(),
            )
        })
        .collect()
}
