//! Whether ruby-lsp can extract a selection of a Ruby text without changing what the code does.
//! It moves the selected text as it is: its Extract Method writes `def new_method`, with no
//! parameter, after the method that holds the selection, and its Extract Variable writes a
//! variable before the statement. `ruby -c` passes many of the programs that this breaks.

use std::collections::BTreeSet;
use std::fmt;
use std::iter::successors;
use std::ops::Range;

use super::{Grammar, Node};
use crate::syntax::tree::nodes;

/// Which of ruby-lsp's extractions is asked for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Extraction {
    Variable,
    Method,
}

impl Extraction {
    /// The extraction that ruby-lsp offers under this title.
    pub(crate) fn titled(title: &str) -> Option<Self> {
        match title {
            "Refactor: Extract Variable" => Some(Self::Variable),
            "Refactor: Extract Method" => Some(Self::Method),
            _ => None,
        }
    }
}

/// Why an extraction of a selection would not keep what the code does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Unextractable {
    NoCode,
    Partial,
    SharedLocal(String),
    BoundToItsMethod(&'static str),
    ClassMethod,
}

impl fmt::Display for Unextractable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoCode => f.write_str("the selection holds no code"),
            Self::Partial => f.write_str("the selection is not a whole expression or whole statements"),
            Self::SharedLocal(name) => write!(
                f,
                "the selection and the rest of its method share the local `{name}`, which the new method would not receive"
            ),
            Self::BoundToItsMethod(word) => write!(
                f,
                "the selection holds `{word}`, which means something else in another method"
            ),
            Self::ClassMethod => f.write_str(
                "the selection is in a method of the class itself, and the new method would be one of its instances",
            ),
        }
    }
}

/// What keeps the selection of `text` from being extracted, or `None`. A text that does not
/// parse is left to the check of the change.
pub(crate) fn unextractable(text: &str, selection: Range<usize>, extraction: Extraction) -> Option<Unextractable> {
    let code = code_of(text, selection)?;
    if code.is_empty() {
        return Some(Unextractable::NoCode);
    }
    let tree = Grammar::Ruby.tree(text)?;
    judged(text, tree.root_node(), &code, extraction)
}

/// The selection without the white space at its ends.
fn code_of(text: &str, selection: Range<usize>) -> Option<Range<usize>> {
    let selected = text.get(selection.clone())?;
    let start = selection.start + (selected.len() - selected.trim_start().len());
    Some(start..start + selected.trim().len())
}

fn judged(text: &str, root: Node<'_>, code: &Range<usize>, extraction: Extraction) -> Option<Unextractable> {
    let Some(holder) = whole(root, code) else {
        return Some(Unextractable::Partial);
    };
    match extraction {
        Extraction::Variable => None,
        Extraction::Method => beyond_a_new_method(text, holder, code),
    }
}

/// The node that holds `code-belt` as itself or as whole children of its own.
fn whole<'t>(root: Node<'t>, code: &Range<usize>) -> Option<Node<'t>> {
    let holder = root.named_descendant_for_byte_range(code.start, code.end)?;
    if holder.byte_range() == *code {
        return Some(holder);
    }
    let mut cursor = holder.walk();
    let children: Vec<Node<'t>> = holder.named_children(&mut cursor).collect();
    let starts = children
        .iter()
        .any(|child| child.start_byte() == code.start);
    let ends = children.iter().any(|child| child.end_byte() == code.end);
    (starts && ends).then_some(holder)
}

/// What a method with no parameter, written beside the one that holds `code-belt`, would not have.
fn beyond_a_new_method(text: &str, holder: Node<'_>, code: &Range<usize>) -> Option<Unextractable> {
    // ruby-lsp refuses a selection outside a method itself.
    let method = successors(Some(holder), Node::parent).find(|node| matches!(node.kind(), "method" | "singleton_method"))?;
    if method.kind() == "singleton_method" {
        return Some(Unextractable::ClassMethod);
    }
    let inside = |node: &Node<'_>| code.start <= node.start_byte() && node.end_byte() <= code.end;
    bound_word(method, inside).or_else(|| shared_local(text, method, inside).map(Unextractable::SharedLocal))
}

fn bound_word(method: Node<'_>, inside: impl Fn(&Node<'_>) -> bool) -> Option<Unextractable> {
    nodes(method)
        .filter(|node| inside(node))
        .find_map(|node| {
            ["yield", "super", "return"]
                .into_iter()
                .find(|word| *word == node.kind())
        })
        .map(Unextractable::BoundToItsMethod)
}

/// The first local of `method` that is named both inside and outside the selection.
fn shared_local(text: &str, method: Node<'_>, inside: impl Fn(&Node<'_>) -> bool) -> Option<String> {
    let named: Vec<Node<'_>> = nodes(method)
        .filter(|node| is_name_of_a_value(*node))
        .collect();
    let word = |node: &Node<'_>| text.get(node.byte_range());
    let locals: BTreeSet<&str> = named
        .iter()
        .filter(|node| binds(**node))
        .filter_map(word)
        .collect();
    let outside: BTreeSet<&str> = named
        .iter()
        .filter(|node| !inside(node))
        .filter_map(word)
        .collect();
    named
        .iter()
        .filter(|node| inside(node))
        .filter_map(word)
        .find(|name| locals.contains(name) && outside.contains(name))
        .map(str::to_owned)
}

/// An identifier that may be a local: not the name of a method that is called or defined.
fn is_name_of_a_value(node: Node<'_>) -> bool {
    node.kind() == "identifier"
        && node.parent().is_none_or(|parent| {
            let called = parent.child_by_field_name("method") == Some(node);
            let defined = parent.kind() == "method" && parent.child_by_field_name("name") == Some(node);
            !called && !defined
        })
}

/// The nodes whose identifiers are new locals: parameter lists and the targets of assignments.
const BINDERS: [&str; 11] = [
    "method_parameters",
    "block_parameters",
    "lambda_parameters",
    "optional_parameter",
    "keyword_parameter",
    "splat_parameter",
    "hash_splat_parameter",
    "block_parameter",
    "destructured_parameter",
    "exception_variable",
    "left_assignment_list",
];

fn binds(node: Node<'_>) -> bool {
    node.parent().is_some_and(|parent| {
        // `def f(a = b)` names `b` as a value of the parameter, not as a new one.
        let defaulted = parent.child_by_field_name("value") == Some(node);
        !defaulted && (BINDERS.contains(&parent.kind()) || is_target(parent, node))
    })
}

/// Whether `node` is what an assignment or a `for` loop gives its value to.
fn is_target(parent: Node<'_>, node: Node<'_>) -> bool {
    let field = match parent.kind() {
        "assignment" | "operator_assignment" => "left",
        "for" => "pattern",
        _ => return false,
    };
    parent.child_by_field_name(field) == Some(node)
}

#[cfg(test)]
mod tests {
    use super::{Extraction, Unextractable, unextractable};

    const TEXT: &str = "class Scrub\n  def self.version\n    Cache.version\n  end\n\n  def scrub(node)\n    limit = 100\n    super.tap do\n      remove(node) if node.element?\n      total = width.to_f / limit\n      log(total)\n      yield\n    end\n  end\nend\n";

    fn judged(selected: &str, extraction: Extraction) -> Option<Unextractable> {
        let at = TEXT.find(selected).expect("the selection");
        unextractable(TEXT, at..at + selected.len(), extraction)
    }

    #[test]
    fn a_selection_that_is_no_whole_code_is_refused_for_both_extractions() {
        for extraction in [Extraction::Variable, Extraction::Method] {
            assert_eq!(judged("    ", extraction), Some(Unextractable::NoCode));
            // ruby-lsp writes `new_variable00` for the `1` of `100`, which parses.
            assert_eq!(judged("1", extraction), Some(Unextractable::Partial));
            assert_eq!(
                judged("width.to_f /", extraction),
                Some(Unextractable::Partial)
            );
        }
    }

    #[test]
    fn a_variable_takes_a_whole_expression_that_reads_locals() {
        assert_eq!(judged("width.to_f / limit", Extraction::Variable), None);
        assert_eq!(judged("node.element?", Extraction::Variable), None);
    }

    #[test]
    fn a_method_takes_only_code_that_needs_nothing_of_its_method() {
        let method = |selected| judged(selected, Extraction::Method);
        assert_eq!(method("width.to_f"), None);
        assert_eq!(method("total = width.to_f"), Some(Unextractable::Partial));
        assert_eq!(
            method("width.to_f / limit"),
            Some(Unextractable::SharedLocal("limit".to_owned()))
        );
        assert_eq!(
            method("remove(node) if node.element?"),
            Some(Unextractable::SharedLocal("node".to_owned()))
        );
        assert_eq!(
            method("total = width.to_f / limit"),
            Some(Unextractable::SharedLocal("total".to_owned()))
        );
        assert_eq!(
            method("log(total)"),
            Some(Unextractable::SharedLocal("total".to_owned()))
        );
        assert_eq!(
            method("yield"),
            Some(Unextractable::BoundToItsMethod("yield"))
        );
        assert_eq!(method("Cache.version"), Some(Unextractable::ClassMethod));
    }
}
