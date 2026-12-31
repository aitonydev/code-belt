//! The rows that the text tree of a call chain must draw, derived from the chain's JSON fields alone.
//! `chain_read` reads the text form and compares it with these rows.

use code_contract::{ChainEnd, ChainNode, LinkStatus};

use super::*;

/// One row of a tree: its depth (zero for the target), what it names, its call sites and its mark.
#[derive(Debug, PartialEq)]
pub(super) struct Drawn {
    pub(super) depth: usize,
    pub(super) label: String,
    pub(super) sites: String,
    pub(super) mark: Option<String>,
}

pub(super) fn drawn(depth: usize, label: &str, sites: &str, mark: Option<&str>) -> Drawn {
    Drawn { depth, label: label.to_owned(), sites: sites.to_owned(), mark: mark.map(str::to_owned) }
}

/// The label of a node, as the text form writes it.
fn drawn_label(node: &Value) -> String {
    match serde_json::from_value::<ChainNode>(node.clone()).expect("a node of the contract") {
        ChainNode::Declaration { .. } => {
            let name: Vec<&str> = list(&node["name"]).iter().map(text).collect();
            format!(
                "{} ({}:{})",
                name.join("."),
                text(&node["file"]),
                node["line"]
            )
        }
        ChainNode::Module { .. } => format!("<module> ({})", text(&node["file"])),
        ChainNode::External { .. } => format!(
            "{} (outside the workspace, not inspected)",
            text(&node["spelling"])
        ),
    }
}

/// The call sites of a link, as the text form writes them: the count, then each place.
fn drawn_sites(link: &Value) -> String {
    let places: Vec<String> = list(&link["sites"]).iter().map(place).collect();
    let noun = if places.len() == 1 { "call" } else { "calls" };
    format!("{} {noun}: {}", places.len(), places.join(", "))
}

/// The rows that the text tree of a chain must draw. The target is the first row, and each link is
/// drawn under every declaration that it comes from, in the order of its level.
pub(super) fn drawn_rows(chain: &Value) -> Vec<Drawn> {
    let levels = list(&chain["levels"]);
    let target = list(&levels[0]["asked"])[0].clone();
    let mut rows = vec![drawn(0, &drawn_label(&target), "", None)];
    let mut shown = vec![target.clone()];
    draw_below(levels, &target, 0, &mut shown, &mut rows);
    rows
}

/// The mark of a link, and whether the tree walks on from it. A cycle is marked and not walked. A
/// walk that the tree already shows is marked and not drawn again. A walk is marked when the chain
/// stops at its depth (`last`), and is walked otherwise.
fn link_mark(status: LinkStatus, shown: bool, last: bool, depth: usize) -> (Option<String>, bool) {
    match status {
        LinkStatus::Leaf {} => (None, false),
        LinkStatus::Cycle {} => (Some("already in the chain".to_owned()), false),
        LinkStatus::Walk {} if shown => (Some("shown above".to_owned()), false),
        LinkStatus::Walk {} => {
            let stop = last.then(|| format!("not walked: the chain stops at depth {depth}"));
            (stop, true)
        }
    }
}

/// The rows below `node`, which level `index` asks (counted from zero at level one).
fn draw_below(levels: &[Value], node: &Value, index: usize, shown: &mut Vec<Value>, rows: &mut Vec<Drawn>) {
    let Some(level) = levels.get(index) else {
        return;
    };
    let depth = index + 1;
    for link in list(&level["links"])
        .iter()
        .filter(|link| list(&link["from"]).contains(node))
    {
        let target = &link["node"];
        let status = serde_json::from_value::<LinkStatus>(link["status"].clone()).expect("a link status of the contract");
        let (mark, walks) = link_mark(
            status,
            shown.contains(target),
            levels.get(depth).is_none(),
            depth,
        );
        rows.push(Drawn { depth, label: drawn_label(target), sites: drawn_sites(link), mark });
        if walks {
            shown.push(target.clone());
            draw_below(levels, target, depth, shown, rows);
        }
    }
}

/// The header that names a chain: the noun of its walk, then the declarations that each level asks.
pub(super) fn expected_header(noun: &str, chain: &Value) -> String {
    let levels: Vec<String> = list(&chain["levels"])
        .iter()
        .map(|level| {
            let count = list(&level["asked"]).len();
            let unit = if count == 1 {
                "declaration"
            } else {
                "declarations"
            };
            format!("level {} asked {count} {unit}", level["depth"])
        })
        .collect();
    format!("{noun}, outwards: {}", levels.join(" · "))
}

/// The line that ends a chain, as its end gives it.
pub(super) fn expected_ending(noun: &str, chain: &Value) -> String {
    match serde_json::from_value::<ChainEnd>(chain["end"].clone()).expect("a chain end of the contract") {
        ChainEnd::Exhausted {} => format!("the chain has no further {noun} to walk"),
        ChainEnd::AtDepth { depth } => {
            format!("the chain stops at depth {depth}, and its last level has {noun} that it does not walk")
        }
    }
}
