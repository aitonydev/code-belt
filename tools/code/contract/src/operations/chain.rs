//! Call chains: `refs --usage call --depth n` walks the callers of a symbol outwards, and
//! `uses --usage call --depth n` walks its callees. Each level asks the one-level operation of
//! each declaration of the level before, so a chain is the one-level answer, repeated.

use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{Refusal, Span, SymbolName, Usage, WorkspacePath};

/// The deepest chain that Code Belt answers, in levels. Each level asks one question of the one-level
/// operation for each declaration of the level before, so the work grows with the fan-out of every
/// level. Five levels cover a path from an entry point down to the code it reaches, and a longer
/// list of declarations is one that a reader cannot follow in the text form. A request above it is
/// refused by name, with this bound.
pub const CHAIN_DEPTH_BOUND: u32 = 5;

/// The levels of a chain, from the target outwards. Level one is the target's own callers or
/// callees, as the one-level answer gives them.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CallChain {
    pub levels: Vec<ChainLevel>,
    /// Why the chain stopped.
    pub end: ChainEnd,
}

/// One level of a chain: the declarations that the question was asked of, and what they link to.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChainLevel {
    /// The level, counted from one at the target.
    #[specta(type = ait_core::PositiveU32)]
    pub depth: NonZeroU32,
    /// The declarations asked at this level. Level one asks the target; each later level asks the
    /// links of the level before that are walked. Its count is the length of this list.
    pub asked: Vec<ChainNode>,
    /// The callers or callees that the asked declarations link to, each with its call sites. In the
    /// order of the node.
    pub links: Vec<ChainLink>,
}

/// One caller or callee of a level, with the call sites that link it to the level before.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChainLink {
    pub node: ChainNode,
    /// Every call site that links the node to the level before. In the order of file and position.
    pub sites: Vec<Span>,
    /// The declarations asked at this level that the sites lead to: the ones that the node calls,
    /// for callers, and the ones that call it, for callees. Its parents in the tree of the chain.
    pub from: Vec<ChainNode>,
    /// Whether the chain walks the node further.
    pub status: LinkStatus,
}

/// A place in a chain.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Type)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ChainNode {
    /// A declaration of the workspace, by its name and the line of its declaration.
    Declaration {
        file: WorkspacePath,
        name: SymbolName,
        #[specta(type = ait_core::PositiveU32)]
        line: NonZeroU32,
    },
    /// A call at the top level of a file, which has no declaration to walk into. The key of the
    /// callers names it `<module>`.
    Module { file: WorkspacePath },
    /// A callee that lies outside the workspace, which Code Belt does not inspect.
    External { spelling: String },
}

/// What the chain does with a link.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LinkStatus {
    /// A declaration that the next level asks, unless the chain stops at its depth.
    Walk {},
    /// A declaration that the chain already holds, at an earlier level or as the target. It is
    /// marked, and not walked again.
    Cycle {},
    /// A module or a callee outside the workspace: there is nothing to walk into.
    Leaf {},
}

/// Why a chain stopped.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChainEnd {
    /// No declaration of the last level has a caller or callee left to walk.
    Exhausted {},
    /// The chain stopped at the requested depth, and its last level holds declarations that were
    /// not walked.
    AtDepth {
        #[specta(type = ait_core::PositiveU32)]
        depth: NonZeroU32,
    },
}

/// Admits the depth and the usage of a request. One level is the one-level answer, with any usage.
/// More than one level needs the usage `call`, and no more than [`CHAIN_DEPTH_BOUND`] levels.
/// Returns the depth of a chain, or `None` for the one-level answer.
pub fn admit_depth(usage: Option<Usage>, depth: Option<NonZeroU32>) -> Result<Option<NonZeroU32>, Refusal> {
    let Some(depth) = depth.filter(|depth| depth.get() > 1) else {
        return Ok(None);
    };
    if usage != Some(Usage::Call) {
        return Err(Refusal::ChainNeedsCallUsage { depth });
    }
    if depth.get() > CHAIN_DEPTH_BOUND {
        return Err(Refusal::ChainDepthAboveBound { depth, bound: CHAIN_DEPTH_BOUND });
    }
    Ok(Some(depth))
}
