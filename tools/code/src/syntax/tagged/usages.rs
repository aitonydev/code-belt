//! What a reference does, as the reference captures of a grammar's tags query say: the name of a
//! call, or a name in a type; and every identifier of a text, for the question of what it uses.

use std::collections::HashMap;

use code_contract::Usage;
use tree_sitter::{QueryCursor, StreamingIterator};

use super::Grammar;
use crate::syntax::usage::Identifier;

const USAGES: [(&str, Usage); 2] = [
    ("reference.call", Usage::Call),
    ("reference.type", Usage::Type),
];

/// The usage of each name a reference capture holds, by the byte where the name starts; `None`
/// when the text does not parse cleanly. A pattern with a property predicate, such as Ruby's
/// `#is-not? local` on a bare identifier, needs a scope analysis this reader does not make, so its
/// names stay other uses rather than claim a call a local variable could be.
pub(crate) fn usages(text: &str, grammar: Grammar) -> Option<HashMap<usize, Usage>> {
    let tree = grammar.tree(text)?;
    let query = grammar.query()?;
    let name = query.capture_index_for_name("name")?;
    let usage_of = |index: u32| {
        let capture = *query.capture_names().get(usize::try_from(index).ok()?)?;
        USAGES
            .into_iter()
            .find_map(|(named, usage)| (named == capture).then_some(usage))
    };
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), text.as_bytes());
    let mut found = HashMap::new();
    while let Some(matched) = matches.next() {
        let decidable = query.property_predicates(matched.pattern_index).is_empty();
        let usage = matched
            .captures()
            .iter()
            .find_map(|capture| usage_of(capture.index));
        let named = matched
            .captures()
            .iter()
            .find(|capture| capture.index == name);
        if let (true, Some(usage), Some(named)) = (decidable, usage, named) {
            found.insert(named.node.start_byte(), usage);
        }
    }
    Some(found)
}

/// Every identifier of the text, in order, and whether it is the name that its declaration
/// declares; `None` when the text does not parse cleanly.
pub(crate) fn identifiers(text: &str, grammar: Grammar) -> Option<Vec<Identifier>> {
    let tree = grammar
        .tree(text)
        .filter(|tree| !tree.root_node().has_error())?;
    let mut found = Vec::new();
    let mut pending = vec![tree.root_node()];
    while let Some(node) = pending.pop() {
        if node.child_count() == 0 && named_identifier(node.kind()) {
            let declares = node
                .parent()
                .is_some_and(|parent| declaring(parent.kind()) && parent.child_by_field_name("name") == Some(node));
            found.push(Identifier { start: node.start_byte(), end: node.end_byte(), declares });
        }
        pending.extend(node.children(&mut node.walk()));
    }
    found.sort_by_key(|identifier| identifier.start);
    Some(found)
}

/// The kinds of node whose `name` declares it: a declaration, definition, declarator, spec or
/// parameter, or Ruby's class, module and method. A call also has a `name`, and declares nothing.
fn declaring(kind: &str) -> bool {
    const ENDINGS: [&str; 5] = [
        "declaration",
        "definition",
        "declarator",
        "spec",
        "parameter",
    ];
    ENDINGS.iter().any(|ending| kind.ends_with(ending)) || matches!(kind, "class" | "module" | "method" | "singleton_method")
}

/// The kinds of leaf that name something in the four grammars: Go's field, type and package
/// identifiers, Java's type identifiers, and Ruby's constants among them.
fn named_identifier(kind: &str) -> bool {
    kind.ends_with("identifier") || kind == "constant"
}

#[cfg(test)]
mod tests {
    use code_contract::Usage;

    use super::{Grammar, identifiers, usages};

    fn spelled(text: &str, grammar: Grammar) -> Vec<(&str, bool)> {
        identifiers(text, grammar)
            .expect("the text parses")
            .iter()
            .map(|identifier| (&text[identifier.start..identifier.end], identifier.declares))
            .collect()
    }

    #[test]
    fn every_identifier_is_listed_with_whether_it_declares_its_name() {
        assert_eq!(
            spelled(
                "package p\n\nfunc A(k string) T { return b.C(k) }\n",
                Grammar::Go
            ),
            [
                ("p", false),
                ("A", true),
                ("k", true),
                ("string", false),
                ("T", false),
                ("b", false),
                ("C", false),
                ("k", false)
            ]
        );
        assert_eq!(
            spelled("class X { int f() { return g(); } }", Grammar::Java),
            [("X", true), ("f", true), ("g", false)]
        );
        assert_eq!(
            spelled("class Message < Base\nend\n", Grammar::Ruby),
            [("Message", true), ("Base", false)]
        );
        assert!(identifiers("func (", Grammar::Go).is_none());
    }

    fn usage(text: &str, grammar: Grammar, nth: usize, name: &str) -> Option<Usage> {
        let at = text
            .match_indices(name)
            .nth(nth)
            .expect("the name occurs")
            .0;
        usages(text, grammar)
            .expect("the text parses")
            .get(&at)
            .copied()
    }

    #[test]
    fn calls_in_python_go_java_and_ruby_are_calls() {
        let python = "def merge(a):\n    return a\n\nmerge(1)\nsession.merge(2)\nvalue = merge\n";
        assert_eq!(
            usage(python, Grammar::Python, 1, "merge"),
            Some(Usage::Call)
        );
        assert_eq!(
            usage(python, Grammar::Python, 2, "merge"),
            Some(Usage::Call)
        );
        assert_eq!(
            usage(python, Grammar::Python, 3, "merge"),
            None,
            "a read is not a call"
        );
        let go = "package m\n\nfunc Route() {}\n\nfunc use(m Mux) { Route(); m.Route() }\n";
        assert_eq!(usage(go, Grammar::Go, 1, "Route"), Some(Usage::Call));
        assert_eq!(usage(go, Grammar::Go, 2, "Route"), Some(Usage::Call));
        assert_eq!(usage(go, Grammar::Go, 0, "Mux"), Some(Usage::Type));
        let java = "class R { void read() { this.read(); read(); } }\n";
        assert_eq!(usage(java, Grammar::Java, 1, "read"), Some(Usage::Call));
        assert_eq!(usage(java, Grammar::Java, 2, "read"), Some(Usage::Call));
        let ruby = "def clean(path)\n  path\nend\n\nclean(\"a\")\nUtils.clean(\"b\")\n";
        assert_eq!(usage(ruby, Grammar::Ruby, 1, "clean"), Some(Usage::Call));
        assert_eq!(usage(ruby, Grammar::Ruby, 2, "clean"), Some(Usage::Call));
    }

    #[test]
    fn a_bare_ruby_identifier_is_not_claimed_as_a_call() {
        let ruby = "def clean\n  1\nend\n\ndef run\n  clean = 2\n  clean\nend\n";
        assert_eq!(usage(ruby, Grammar::Ruby, 2, "clean"), None);
        assert_eq!(usages("class {", Grammar::Java), None);
    }
}
