//! A documentation fence can use a symbol without appearing in the outer Rust syntax tree.
//! Project identifiers only. Declaring a binding or resolving a reference needs its own evidence.
use std::collections::BTreeMap;

use super::{HashMap, IDENTIFIERS, NameInFile, Node, Tree, name_range, nodes, tree};

pub(super) fn include<'a>(root: &Tree, source: &'a str, names: &mut HashMap<&'a str, NameInFile>) {
    if !source.contains("```") && !source.contains("~~~") {
        return;
    }
    let docs: Vec<_> = nodes(root.root_node())
        .filter(|n| n.kind() == "doc_comment")
        .collect();
    for block in docs.chunk_by(|a, b| adjacent(*a, *b, source)) {
        let (markdown, offsets) = project(block, source);
        examples(root, &markdown, &offsets, source, names);
    }
}

/// Map Markdown line starts to source byte offsets after stripping doc prefixes.
fn project(block: &[Node<'_>], source: &str) -> (String, BTreeMap<usize, usize>) {
    let mut markdown = String::new();
    let mut offsets = BTreeMap::new();
    for doc in block {
        let mut offset = doc.start_byte();
        for line in source[doc.byte_range()].split_inclusive('\n') {
            let body = line.strip_prefix(' ').unwrap_or(line);
            offsets.insert(markdown.len(), offset + line.len() - body.len());
            markdown.push_str(body);
            offset += line.len();
        }
    }
    (markdown, offsets)
}

fn adjacent(a: Node<'_>, b: Node<'_>, source: &str) -> bool {
    let Some(parent) = b.parent() else {
        return false;
    };
    parent.kind() == "line_comment" && source[a.end_byte()..parent.start_byte()].trim().is_empty()
}

fn examples<'a>(
    root: &Tree,
    markdown: &str,
    offsets: &BTreeMap<usize, usize>,
    source: &'a str,
    names: &mut HashMap<&'a str, NameInFile>,
) {
    let Some(doc) = tree::parse_tree(
        markdown,
        &super::super::formats::Format::MARKDOWN.language(),
    ) else {
        return;
    };
    for body in nodes(doc.root_node()).filter(|n| n.kind() == "code_fence_content" && rust_fence(*n, markdown)) {
        let text = &markdown[body.byte_range()];
        let Some(rust) = tree::parse_tree(text, &root.language()) else {
            continue;
        };
        let candidates = nodes(rust.root_node())
            .filter(|n| IDENTIFIERS.contains(&n.kind()))
            .filter_map(|n| name_range(n, text));
        for (word, start) in candidates.filter_map(|range| {
            let pos = body.start_byte() + range.start;
            let (&row, &original) = offsets.range(..=pos).next_back()?;
            let start = original + (pos - row);
            let word = source.get(start..start + range.len())?;
            (word == &text[range]).then_some((word, start))
        }) {
            names.entry(word).or_default().code.insert(start);
        }
    }
}

fn rust_fence(body: Node<'_>, markdown: &str) -> bool {
    let Some(info) = body
        .parent()
        .and_then(|node| tree::child(node, "info_string"))
    else {
        return true;
    };
    let mut words = markdown[info.byte_range()].split([',', ' ', '\t']);
    // A target-specific ignore overrides plain ignore in rustdoc 1.88+.
    // This pass collects candidates without choosing a compilation target.
    let conditional = words.clone().any(|word| word.starts_with("ignore-"));
    words.all(|word| {
        matches!(
            word,
            "" | "rust"
                | "should_panic"
                | "no_run"
                | "edition2015"
                | "edition2018"
                | "edition2021"
                | "edition2024"
                | "standalone_crate"
                | "test_harness"
        ) || word.starts_with("ignore-")
            || (word == "ignore" && conditional)
    })
}
