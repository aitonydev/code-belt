//! The walk of a call chain. A question of one declaration gives the calls that link to it; the walk
//! groups them by what they link to, marks a declaration that the chain already holds, and asks the
//! next level of the declarations that it walks. It asks no provider itself, so its rules are
//! tested without a server.

#[cfg(test)]
#[path = "chain_tests.rs"]
mod tests;

use std::collections::{BTreeMap, HashSet};
use std::num::NonZeroU32;

use ait_core::Outcome;
use code_contract::{
    CallChain, ChainEnd, ChainLevel, ChainLink, ChainNode, CodeSymbol, Gap, LinkStatus, Refusal, Selector, Span,
};

use crate::Ending;

/// One call that a question found: the node that it links to, and the place where it is made.
pub(crate) struct Call {
    pub(crate) to: ChainNode,
    pub(crate) site: Span,
}

/// What a question of one declaration found. A question that was not answered in full adds its gap,
/// which names the step, beside the calls it did find.
#[derive(Default)]
pub(crate) struct Step {
    pub(crate) calls: Vec<Call>,
    pub(crate) gaps: Vec<Gap>,
}

/// A walked chain, with the gaps of every step that it took.
pub(crate) struct Walked {
    pub(crate) chain: CallChain,
    pub(crate) gaps: Vec<Gap>,
}

/// The node of a symbol that a walk starts from or asks: its first declaration. A symbol has at
/// least one declaration, so the node exists unless the symbol is empty.
pub(crate) fn declared(symbol: &CodeSymbol) -> Option<ChainNode> {
    let declaration = symbol.declarations().first()?;
    Some(ChainNode::Declaration {
        file: declaration.span.file().clone(),
        name: symbol.name().clone(),
        line: declaration.span.start().line,
    })
}

/// The value, the population and the gaps of a one-level answer that a chain walks from.
pub(crate) type Parts<T> = Result<(T, u32, Vec<Gap>), Ending>;

/// The population and the gaps of the one-level answer that a chain walks from. A refused or
/// cancelled answer ends the chain before it starts.
pub(crate) fn one_level<T>(outcome: Outcome<T, Gap, Refusal>) -> Parts<T> {
    match outcome {
        Outcome::Answered { value, coverage } => Ok((value, coverage.population, Vec::new())),
        Outcome::Incomplete { value, coverage } => Ok((value, coverage.population(), coverage.gaps().to_vec())),
        Outcome::Refused { refusal } => Err(Ending::Refused(refusal)),
        Outcome::Unavailable { missing } => Err(Ending::Unavailable(missing)),
        Outcome::Cancelled {} => Err(Ending::Cancelled),
    }
}

/// The selector that asks a declaration of a chain again: its file, its name and its line. A module
/// and an external callee are no declaration, so they have none.
pub(crate) fn selector(node: &ChainNode) -> Option<Selector> {
    let ChainNode::Declaration { file, name, line } = node else {
        return None;
    };
    Some(Selector::Symbol { file: file.clone(), name: name.clone(), line: Some(*line) })
}

/// Walks the levels of a chain from `root` up to `depth`. `first` is the question of the root, and
/// `ask` asks one declaration of a later level, with the level that its calls make.
pub(crate) fn walk(
    root: &ChainNode,
    first: Step,
    depth: NonZeroU32,
    mut ask: impl FnMut(&ChainNode, NonZeroU32) -> Result<Step, Ending>,
) -> Result<Walked, Ending> {
    let mut held = HashSet::from([root.clone()]);
    let mut asked = vec![root.clone()];
    let mut gaps = first.gaps;
    let mut calls: Vec<Asked> = first
        .calls
        .into_iter()
        .map(|call| (root.clone(), call))
        .collect();
    let mut level = NonZeroU32::MIN;
    let mut levels = Vec::new();
    loop {
        let links = link(calls, &mut held);
        let next: Vec<ChainNode> = links
            .iter()
            .filter(|link| link.status == LinkStatus::Walk {})
            .map(|link| link.node.clone())
            .collect();
        levels.push(ChainLevel { depth: level, asked: std::mem::take(&mut asked), links });
        if next.is_empty() {
            return Ok(finish(levels, ChainEnd::Exhausted {}, gaps));
        }
        if level == depth {
            return Ok(finish(levels, ChainEnd::AtDepth { depth }, gaps));
        }
        level = level.saturating_add(1);
        calls = next.iter().try_fold(Vec::new(), |mut calls, node| {
            let step = ask(node, level)?;
            gaps.extend(step.gaps);
            calls.extend(step.calls.into_iter().map(|call| (node.clone(), call)));
            Ok::<_, Ending>(calls)
        })?;
        asked = next;
    }
}

/// Ends the walk. A gap that several steps share, such as an unreadable file that each step reads,
/// is named once, where it first appears.
fn finish(levels: Vec<ChainLevel>, end: ChainEnd, mut gaps: Vec<Gap>) -> Walked {
    let mut named = HashSet::new();
    gaps.retain(|gap| named.insert(gap.clone()));
    Walked { chain: CallChain { levels, end }, gaps }
}

/// A call, with the asked declaration of the level that made it, or that it calls.
type Asked = (ChainNode, Call);

/// Groups the calls of a level by the node that they link to, in the order of the node. A
/// declaration that `held` already names is a cycle; any other declaration is walked, and is held
/// from now on. A module or a callee outside the workspace is a leaf.
fn link(calls: Vec<Asked>, held: &mut HashSet<ChainNode>) -> Vec<ChainLink> {
    let mut grouped: BTreeMap<ChainNode, (Vec<ChainNode>, Vec<Span>)> = BTreeMap::new();
    for (from, call) in calls {
        let (froms, sites) = grouped.entry(call.to).or_default();
        froms.push(from);
        sites.push(call.site);
    }
    grouped
        .into_iter()
        .map(|(node, (mut from, mut sites))| {
            from.sort();
            from.dedup();
            sites.sort();
            sites.dedup();
            let status = if !matches!(node, ChainNode::Declaration { .. }) {
                LinkStatus::Leaf {}
            } else if held.insert(node.clone()) {
                LinkStatus::Walk {}
            } else {
                LinkStatus::Cycle {}
            };
            ChainLink { node, sites, from, status }
        })
        .collect()
}

/// The step of a chain that a question of `node` gives, at `level`. A question that is not answered
/// in full, or that is refused or unavailable, adds a gap that names the step; the calls it did find
/// are kept. A cancelled question ends the walk.
pub(crate) fn step<T>(
    level: NonZeroU32,
    node: &ChainNode,
    outcome: Result<Outcome<T, Gap, Refusal>, Ending>,
    calls: impl Fn(&T) -> Vec<Call>,
) -> Result<Step, Ending> {
    match crate::settled(outcome) {
        Outcome::Answered { value, .. } => Ok(Step { calls: calls(&value), gaps: Vec::new() }),
        Outcome::Incomplete { value, coverage } => {
            let mut gaps = unanswered(level, node, INCOMPLETE.to_owned());
            gaps.extend(coverage.gaps().iter().cloned());
            Ok(Step { calls: calls(&value), gaps })
        }
        Outcome::Refused { refusal } => Ok(Step { calls: Vec::new(), gaps: unanswered(level, node, refusal.to_string()) }),
        Outcome::Unavailable { missing } => Ok(Step { calls: Vec::new(), gaps: unanswered(level, node, missing.to_string()) }),
        Outcome::Cancelled {} => Err(Ending::Cancelled),
    }
}

const INCOMPLETE: &str = "its answer is incomplete, and its gaps are listed with the chain";

/// The gap that names a step asked of a declaration. A module or a callee outside the workspace is
/// never asked, so it names no step.
fn unanswered(level: NonZeroU32, node: &ChainNode, reason: String) -> Vec<Gap> {
    match node {
        ChainNode::Declaration { file, name, line } => {
            vec![Gap::ChainStep { depth: level, file: file.clone(), name: name.clone(), line: *line, reason }]
        }
        ChainNode::Module { .. } | ChainNode::External { .. } => Vec::new(),
    }
}
