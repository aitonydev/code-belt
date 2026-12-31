//! The text of a call chain: the declarations of each level, indented under the declaration that
//! they call or that calls them. A declaration that the chain shows already is marked, and not
//! shown again.

use std::collections::HashSet;

use ait_cli::count_noun as count;
use code_contract::{CallChain, ChainEnd, ChainLink, ChainNode, LinkStatus};

use super::lines::line;

/// The tree of a chain, after the count of the declarations asked at each level. `noun` names what
/// the chain walks: `callers` or `callees`.
pub(crate) fn tree(text: &mut String, noun: &str, chain: &CallChain) {
    let asked: Vec<String> = chain
        .levels
        .iter()
        .map(|level| {
            format!(
                "level {} asked {}",
                level.depth,
                count(level.asked.len(), "declaration")
            )
        })
        .collect();
    line(text, &format!("{noun}, outwards: {}", asked.join(" · ")));
    if let Some(root) = chain.levels.first().and_then(|level| level.asked.first()) {
        line(text, &format!("  {}", label(root)));
        let mut shown = HashSet::from([root.clone()]);
        branch(text, chain, root, 0, 2, &mut shown);
    }
    line(text, &ending(chain, noun));
}

/// The links of the level after `level` that come from `node`, each printed under it.
fn branch(text: &mut String, chain: &CallChain, node: &ChainNode, level: usize, indent: usize, shown: &mut HashSet<ChainNode>) {
    let links = chain
        .levels
        .get(level)
        .into_iter()
        .flat_map(|level| &level.links);
    for link in links.filter(|link| link.from.contains(node)) {
        let row = format!(
            "{}{}  {}",
            "  ".repeat(indent),
            label(&link.node),
            sites(link)
        );
        match (link.status, shown.contains(&link.node)) {
            (LinkStatus::Leaf {}, _) => line(text, &row),
            (LinkStatus::Cycle {}, _) => line(text, &format!("{row} · already in the chain")),
            (LinkStatus::Walk {}, true) => line(text, &format!("{row} · shown above")),
            (LinkStatus::Walk {}, false) => {
                let depth = level + 1;
                let stop = chain.levels.get(depth).map_or_else(
                    || format!(" · not walked: the chain stops at depth {depth}"),
                    |_| String::new(),
                );
                line(text, &format!("{row}{stop}"));
                shown.insert(link.node.clone());
                branch(text, chain, &link.node, depth, indent + 2, shown);
            }
        }
    }
}

/// The name of a declaration with its line, `<module>` for a top-level call, or a callee outside
/// the workspace, which Code Belt does not inspect.
fn label(node: &ChainNode) -> String {
    match node {
        ChainNode::Declaration { file, name, line } => format!("{name} ({file}:{line})"),
        ChainNode::Module { file } => format!("<module> ({file})"),
        ChainNode::External { spelling } => {
            format!("{spelling} (outside the workspace, not inspected)")
        }
    }
}

/// The call sites that link a node to the level before, with their count.
fn sites(link: &ChainLink) -> String {
    let places: Vec<String> = link.sites.iter().map(ToString::to_string).collect();
    format!("{}: {}", count(link.sites.len(), "call"), places.join(", "))
}

fn ending(chain: &CallChain, noun: &str) -> String {
    match chain.end {
        ChainEnd::Exhausted {} => format!("the chain has no further {noun} to walk"),
        ChainEnd::AtDepth { depth } => {
            format!("the chain stops at depth {depth}, and its last level has {noun} that it does not walk")
        }
    }
}
