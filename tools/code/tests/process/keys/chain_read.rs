//! Reads the text tree of a call chain back from its lines, and compares it with the rows that the
//! chain's JSON fields must draw (`chain_drawn`). Each row must name the same declaration, at the
//! same level, with the same call sites and the same mark.

use std::path::Path;

use super::chain_drawn::{Drawn, drawn_rows, expected_ending, expected_header};
use super::*;

/// Reads the rows of a tree in their order. A row's depth is one more than the nearest row above it
/// that is indented less, so the reader needs no width of an indent: the target has depth zero.
/// Two spaces after the label start the call sites, and " · " starts the mark.
fn read_rows(lines: &[&str]) -> Vec<Drawn> {
    let mut open: Vec<(usize, usize)> = Vec::new();
    lines
        .iter()
        .map(|line| {
            let body = line.trim_start_matches(' ');
            let indent = line.len() - body.len();
            while open.last().is_some_and(|(above, _)| *above >= indent) {
                open.pop();
            }
            let depth = open.last().map_or(0, |(_, depth)| depth + 1);
            open.push((indent, depth));
            let (label, rest) = body.split_once("  ").unwrap_or((body, ""));
            let (sites, mark) = match rest.split_once(" · ") {
                Some((sites, mark)) => (sites, Some(mark.to_owned())),
                None => (rest, None),
            };
            Drawn { depth, label: label.to_owned(), sites: sites.to_owned(), mark }
        })
        .collect()
}

/// The header, the rows and the ending of the chain in a text answer.
fn read_tree(output: &str) -> (String, Vec<Drawn>, String) {
    let lines: Vec<&str> = output.lines().collect();
    let header = lines
        .iter()
        .position(|line| line.starts_with("callers, outwards: ") || line.starts_with("callees, outwards: "))
        .expect("the header of the chain");
    let ending = header
        + 1
        + lines[header + 1..]
            .iter()
            .position(|line| line.starts_with("the chain "))
            .expect("the ending of the chain");
    let rows = read_rows(&lines[header + 1..ending]);
    (lines[header].to_owned(), rows, lines[ending].to_owned())
}

/// Asks one chain in both forms, and compares the text tree with the JSON fields. `required` lists
/// text that the chain must draw, so that the comparison cannot pass on a chain with no such row.
fn compare_forms(root: &Path, operation: &str, target: &str, noun: &str, required: &[&str]) {
    let answer = outcome(
        root,
        operation,
        target,
        &["--usage", "call", "--depth", "2"],
        0,
    );
    assert_eq!(answer["kind"], "answered", "{operation} {target}: {answer}");
    let chain = &answer["value"]["chain"];
    let output = code(
        root,
        &[operation, target, "--usage", "call", "--depth", "2"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{operation} {target}: {output:?}"
    );
    let (header, rows, ending) = read_tree(&stdout(&output));
    assert_eq!(
        header,
        expected_header(noun, chain),
        "{operation} {target}: the header"
    );
    assert_eq!(
        ending,
        expected_ending(noun, chain),
        "{operation} {target}: the ending"
    );
    let expected = drawn_rows(chain);
    for fragment in required {
        assert!(
            expected.iter().any(|row| {
                row.label.contains(fragment)
                    || row
                        .mark
                        .as_deref()
                        .is_some_and(|mark| mark.contains(fragment))
            }),
            "{operation} {target}: the chain draws {fragment}: {expected:#?}"
        );
    }
    assert_eq!(
        rows, expected,
        "{operation} {target}: the text rows name the JSON nodes, their levels, call sites and marks"
    );
}

#[test]
fn the_text_tree_of_a_chain_draws_the_nodes_levels_and_marks_of_its_json_form() {
    let root = make_fixture("typescript");
    compare_forms(
        root.path(),
        "refs",
        "packages/core/src/named.ts#greet",
        "callers",
        &["already in the chain", "not walked", "<module> ("],
    );
    compare_forms(
        root.path(),
        "uses",
        "packages/core/src/pipeline.ts#runPipeline",
        "callees",
        &["outside the workspace, not inspected"],
    );
}
