//! Which methods of a Ruby text only their own object may call.

use std::iter::successors;

use super::{Grammar, Node};
use crate::syntax::tree::nodes;

/// What one statement of a body says about who may call a method.
enum Says {
    /// A bare `private`, `protected` or `public`: whether the methods after it are hidden.
    FromHere(bool),
    /// The same word given the method, as `private def x` or `private :x`.
    ThisOne(bool),
}

/// Whether the method whose name starts at `at` is private or protected in the body that holds
/// it. A text that does not parse, and a method written inside another statement, are read as
/// public.
pub(crate) fn hidden_method(text: &str, at: usize) -> bool {
    let Some(tree) = Grammar::Ruby.tree(text) else {
        return false;
    };
    let method = nodes(tree.root_node()).find_map(|node| {
        let name = node.child_by_field_name("name")?;
        (node.kind() == "method" && name.start_byte() == at).then_some((node, name))
    });
    method.is_some_and(|(method, name)| hidden_in_body(text, method, &text[name.byte_range()]))
}

/// The body that holds the method, which `private def x` puts inside a call.
fn body_of(method: Node<'_>) -> Option<Node<'_>> {
    successors(method.parent(), Node::parent).find(|node| matches!(node.kind(), "body_statement" | "program"))
}

fn hidden_in_body(text: &str, method: Node<'_>, name: &str) -> bool {
    let Some(body) = body_of(method) else {
        return false;
    };
    let said: Vec<(usize, Says)> = body
        .named_children(&mut body.walk())
        .filter_map(|statement| Some((statement.start_byte(), says(text, statement, name)?)))
        .collect();
    given_it(&said).unwrap_or_else(|| in_force_at(&said, method.start_byte()))
}

/// What the last word that was given the method says of it.
fn given_it(said: &[(usize, Says)]) -> Option<bool> {
    said.iter().rev().find_map(|(_, says)| match says {
        Says::ThisOne(hides) => Some(*hides),
        Says::FromHere(_) => None,
    })
}

/// Whether the last bare word before `at` hides what follows it; with none, a method is public.
fn in_force_at(said: &[(usize, Says)], at: usize) -> bool {
    said.iter()
        .rev()
        .filter(|(start, _)| *start < at)
        .find_map(|(_, says)| match says {
            Says::FromHere(hides) => Some(*hides),
            Says::ThisOne(_) => None,
        })
        .unwrap_or(false)
}

fn says(text: &str, statement: Node<'_>, name: &str) -> Option<Says> {
    let (word, arguments) = word_of(statement)?;
    let hides = hides(&text[word.byte_range()])?;
    match arguments {
        None => Some(Says::FromHere(hides)),
        Some(arguments) => names(text, arguments, name).then_some(Says::ThisOne(hides)),
    }
}

/// The word of a statement that may be a modifier, with what it is given.
fn word_of(statement: Node<'_>) -> Option<(Node<'_>, Option<Node<'_>>)> {
    match statement.kind() {
        "identifier" => Some((statement, None)),
        "call" => statement
            .child_by_field_name("method")
            .zip(statement.child_by_field_name("arguments"))
            .map(|(method, arguments)| (method, Some(arguments))),
        _ => None,
    }
}

fn hides(word: &str) -> Option<bool> {
    match word {
        "private" | "protected" => Some(true),
        "public" => Some(false),
        _ => None,
    }
}

/// Whether the arguments hold the method `name`, as its definition or as its symbol.
fn names(text: &str, arguments: Node<'_>, name: &str) -> bool {
    arguments
        .named_children(&mut arguments.walk())
        .any(|argument| match argument.child_by_field_name("name") {
            Some(defined) => &text[defined.byte_range()] == name,
            None => text[argument.byte_range()].strip_prefix(':') == Some(name),
        })
}
