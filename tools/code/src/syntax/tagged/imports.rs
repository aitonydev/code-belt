//! Where each import of a Go or Java file names what it imports. The owner of each language
//! resolves the name: Go's own `go list` the package of an import path, and the Java provider the
//! type of an imported name.

use std::ops::Range;
use std::sync::LazyLock;

use tree_sitter::{Query, QueryCursor, StreamingIterator};

use super::{Grammar, Node};

/// A blank import runs its package's initialisation, a blank variable's call runs with its own
/// package's, and `//export` gives a function to C. No name refers to any of them.
const UNNAMED_EFFECTS: &str = r#"
((import_spec name: (blank_identifier) path: (_) @effect) (#not-eq? @effect "\"embed\""))
((var_spec name: (identifier) @blank
   value: (expression_list (call_expression function: [(identifier) (selector_expression) (func_literal)]) @effect))
 (#eq? @blank "_"))
((comment) @effect (#match? @effect "^//export "))
"#;

/// Where each such effect of a Go file starts. `None` when the text does not parse cleanly.
pub(crate) fn unnamed_effects(text: &str) -> Option<Vec<usize>> {
    static EFFECTS: LazyLock<Option<(Query, u32)>> = LazyLock::new(|| {
        let query = Query::new(&Grammar::Go.language(), UNNAMED_EFFECTS).ok()?;
        let effect = query.capture_index_for_name("effect")?;
        Some((query, effect))
    });
    let tree = Grammar::Go.tree(text)?;
    let (query, effect) = EFFECTS.as_ref()?;
    let mut found = Vec::new();
    QueryCursor::new()
        .matches(query, tree.root_node(), text.as_bytes())
        .for_each(|matched| {
            let effects = matched
                .captures()
                .iter()
                .filter(|capture| capture.index == *effect);
            found.extend(effects.map(|capture| capture.node.start_byte()));
        });
    (!tree.root_node().has_error()).then_some(found)
}

/// The reader of the place that one import node names.
type Place = fn(Node<'_>) -> Option<Range<usize>>;

/// The place that names each import of the text: the path of a Go import, without its quotes, or
/// the last identifier of a Java import's name, which is a type, a static member, or the package
/// of a wildcard import. `None` when the text does not parse cleanly or its grammar has no reader.
pub(crate) fn import_places(text: &str, grammar: Grammar) -> Option<Vec<Range<usize>>> {
    let text = match grammar {
        Grammar::Go => head_of_go(text),
        _ => text,
    };
    let tree = grammar.tree(text)?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }
    let (kind, place): (&str, Place) = match grammar {
        Grammar::Go => ("import_spec", go_path),
        Grammar::Java => ("import_declaration", java_name),
        Grammar::Python | Grammar::Ruby => return None,
    };
    let mut found = Vec::new();
    descend(root, kind, &mut found);
    Some(found.into_iter().filter_map(place).collect())
}

/// The part of a Go file that holds its imports: all before its first other declaration. Go 1.26
/// writes `new("text")`, which tree-sitter-go 0.25.0 cannot read, and a fault further down hides no
/// import.
fn head_of_go(text: &str) -> &str {
    let declares = |line: &&str| {
        ["func ", "type ", "var ", "const "]
            .iter()
            .any(|word| line.starts_with(word))
    };
    let head = text
        .split_inclusive('\n')
        .take_while(|line| !declares(line))
        .map(str::len)
        .sum();
    text.get(..head).unwrap_or(text)
}

fn descend<'t>(node: Node<'t>, kind: &str, found: &mut Vec<Node<'t>>) {
    if node.kind() == kind {
        found.push(node);
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        descend(child, kind, found);
    }
}

/// The text of a Go import path between its quotes.
fn go_path(spec: Node<'_>) -> Option<Range<usize>> {
    let path = spec.child_by_field_name("path")?;
    let range = path.byte_range();
    (range.len() > 2).then(|| range.start + 1..range.end - 1)
}

/// The last identifier of the name that a Java import declaration imports.
fn java_name(import: Node<'_>) -> Option<Range<usize>> {
    let mut cursor = import.walk();
    let name = import
        .named_children(&mut cursor)
        .find(|child| matches!(child.kind(), "scoped_identifier" | "identifier"))?;
    let last = name.child_by_field_name("name").unwrap_or(name);
    Some(last.byte_range())
}
