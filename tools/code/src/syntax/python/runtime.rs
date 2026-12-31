//! The names that Python code looks up while it runs: a string that spells a name, or a name put
//! together for `getattr` and the like. No language server resolves either.

use super::super::tree::{ancestors, children, nodes};
use super::{Node, parsed};

/// The functions that look an attribute up by name, each with the argument that holds the name.
const LOOKUPS: &[(&str, usize)] = &[
    ("getattr", 1),
    ("hasattr", 1),
    ("setattr", 1),
    ("delattr", 1),
    ("methodcaller", 0),
    ("operator.methodcaller", 0),
    ("attrgetter", 0),
    ("operator.attrgetter", 0),
];

/// The byte of `line` and `column`, both from 1.
fn byte_at(text: &str, line: u32, column: u32) -> Option<usize> {
    let row = usize::try_from(line).ok()?.checked_sub(1)?;
    let above: usize = text.split_inclusive('\n').take(row).map(str::len).sum();
    let (byte, _) = text
        .get(above..)?
        .char_indices()
        .nth(usize::try_from(column).ok()?.checked_sub(1)?)?;
    Some(above + byte)
}

/// The node of the name at `line` and `column`, both from 1.
pub(super) fn node_at<'t>(root: Node<'t>, text: &str, line: u32, column: u32) -> Option<Node<'t>> {
    let byte = byte_at(text, line, column)?;
    root.descendant_for_byte_range(byte, byte)
}

/// The calls that run source which a program holds as text.
const COMPILES: &[&str] = &[
    "exec",
    "eval",
    "compile",
    "builtins.exec",
    "builtins.eval",
    "builtins.compile",
];

/// Which of the places, each a line and a column from 1, stand in a string that the program may
/// read a name from: a name or a path of names alone, as `"handler"`, `"pkg.mod.handler"` and
/// `"pkg.mod:handler"` are, or a string that reads as code in a module that compiles source.
/// `None` when the file does not parse.
pub(crate) fn named_in_strings(text: &str, places: impl Iterator<Item = (u32, u32)>) -> Option<Vec<(u32, u32)>> {
    let tree = parsed(text)?;
    let compiles = compiles_source(tree.root_node(), text);
    let names_it = |(line, column): &(u32, u32)| {
        let Some(node) = node_at(tree.root_node(), text, *line, *column) else {
            return false;
        };
        let written = std::iter::once(node)
            .chain(ancestors(node))
            .find(|node| node.kind() == "string");
        written.is_some_and(|string| {
            !stands_alone(string) && (is_a_path(string, text) || compiles && reads_as_code(text, *line, *column))
        })
    };
    Some(places.filter(names_it).collect())
}

fn compiles_source(root: Node<'_>, text: &str) -> bool {
    nodes(root)
        .filter(|node| node.kind() == "call")
        .filter_map(|call| call.child_by_field_name("function"))
        .any(|function| {
            text.get(function.byte_range())
                .is_some_and(|name| COMPILES.contains(&name))
        })
}

/// Whether the name at the place is more than a word of a sentence or a part of a label.
fn reads_as_code(text: &str, line: u32, column: u32) -> bool {
    byte_at(text, line, column).is_some_and(|start| {
        let part = |part: char| part.is_alphanumeric() || part == '_';
        let length = text[start..]
            .find(|next: char| !part(next))
            .unwrap_or(text.len() - start);
        !mentioned_in_a_sentence(text, start..start + length)
    })
}

/// Whether the mention of a name at the bytes `at` is a word of a sentence, or a part of a
/// hyphenated label, in a string. Nothing can call a method by it: a lookup takes the name or a path
/// alone, and code joins it to its neighbours. `false` when the string could be code.
pub(crate) fn mentioned_in_a_sentence(text: &str, at: std::ops::Range<usize>) -> bool {
    let Some(tree) = parsed(text) else {
        return false;
    };
    let node = tree.root_node().descendant_for_byte_range(at.start, at.end);
    let content = node
        .into_iter()
        .flat_map(|node| std::iter::once(node).chain(ancestors(node)))
        .find(|node| node.kind() == "string_content");
    content.is_some_and(|content| {
        let written = &text[content.byte_range()];
        let (before, after) = (
            &text[content.start_byte()..at.start],
            &text[at.end..content.end_byte()],
        );
        if written.contains(char::is_whitespace) {
            !joined_as_code(before, after) && !is_python(written)
        } else {
            is_in_a_hyphenated_label(written, before, after)
        }
    })
}

/// Whether punctuation that code-belt uses joins a name to what stands before or after it: an attribute,
/// a call, a format field, a `%(name)s` place or a subscript.
fn joined_as_code(before: &str, after: &str) -> bool {
    let attribute = after
        .strip_prefix('.')
        .is_some_and(|rest| rest.starts_with(|next: char| next.is_alphanumeric() || next == '_'));
    attribute || before.ends_with(['.', '{', '(']) || after.starts_with(['(', '=', '[', '}'])
}

/// The text of a string that runs is Python once its escapes are read.
fn is_python(written: &str) -> bool {
    let code = written
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\"", "\"")
        .replace("\\'", "'");
    parsed(&code).is_some_and(|tree| !tree.root_node().has_error())
}

/// `post-invoke-stdout` is a label: a hyphen joins the name to another word, which no Python name
/// does.
fn is_in_a_hyphenated_label(written: &str, before: &str, after: &str) -> bool {
    let word = |part: char| part.is_alphanumeric() || part == '_';
    let label = written.chars().all(|part| word(part) || part == '-');
    let joined = before
        .strip_suffix('-')
        .is_some_and(|rest| rest.ends_with(word))
        || after
            .strip_prefix('-')
            .is_some_and(|rest| rest.starts_with(word));
    label && joined
}

/// A docstring, or another string statement that no code reads.
fn stands_alone(string: Node<'_>) -> bool {
    string
        .parent()
        .is_some_and(|parent| parent.kind() == "expression_statement")
}

fn is_a_path(string: Node<'_>, text: &str) -> bool {
    let mut contents = children(string)
        .into_iter()
        .filter(|part| part.kind() == "string_content");
    let content = contents.next().and_then(|part| text.get(part.byte_range()));
    content.is_some_and(|content| {
        !content.is_empty()
            && content
                .chars()
                .all(|part| part.is_alphanumeric() || matches!(part, '_' | '.' | ':'))
    })
}

/// A name that code puts together while it runs: what it starts and ends with, and the byte where
/// the expression starts.
#[derive(Debug, PartialEq)]
pub(crate) struct Built {
    pub(crate) at: usize,
    start: String,
    end: String,
}

impl Built {
    /// Whether the name could be the one that the code puts together.
    pub(crate) fn may_be(&self, name: &str) -> bool {
        name.len() > self.start.len() + self.end.len() && name.starts_with(&self.start) && name.ends_with(&self.end)
    }
}

/// The first byte at which a module reads its own namespace so that it may use any name it
/// declares: `globals()`, `vars()` or `sys.modules[__name__]`, other than under a key of which a
/// part is written, to add a name, or to hand the namespace to `__import__`.
pub(crate) fn reads_own_names(text: &str) -> Option<usize> {
    let tree = parsed(text)?;
    nodes(tree.root_node())
        .find(|node| is_own_namespace(*node, text) && !reads_one_name_or_none(*node, text))
        .map(|node| node.start_byte())
}

fn is_own_namespace(node: Node<'_>, text: &str) -> bool {
    let written = text.get(node.byte_range()).unwrap_or_default();
    match node.kind() {
        "call" => ["globals()", "vars()"].contains(&written),
        "subscript" => written == "sys.modules[__name__]",
        _ => false,
    }
}

fn reads_one_name_or_none(namespace: Node<'_>, text: &str) -> bool {
    let Some(parent) = namespace.parent() else {
        return false;
    };
    let spelled = |node: Node<'_>, field: &str| {
        node.child_by_field_name(field)
            .and_then(|part| text.get(part.byte_range()))
    };
    match parent.kind() {
        "subscript" => is_assigned(parent) || has_a_written_part(parent, text),
        "attribute" => spelled(parent, "attribute") == Some("update"),
        "argument_list" => parent
            .parent()
            .is_some_and(|call| spelled(call, "function") == Some("__import__")),
        _ => false,
    }
}

fn is_assigned(subscript: Node<'_>) -> bool {
    subscript
        .parent()
        .is_some_and(|up| up.kind() == "assignment" && up.child_by_field_name("left") == Some(subscript))
}

/// A key with no written part, as `globals()[name]`, could name anything.
fn has_a_written_part(subscript: Node<'_>, text: &str) -> bool {
    let mut parts = Vec::new();
    if let Some(key) = subscript.child_by_field_name("subscript") {
        collect(key, text, &mut parts);
    }
    parts.iter().flatten().any(|part| !part.is_empty())
}

/// The names that a file builds for a lookup, where a part of the name is written in the file. A
/// name that comes whole from elsewhere could be any name, so it is not listed.
pub(crate) fn built_names(text: &str) -> Option<Vec<Built>> {
    let tree = parsed(text)?;
    let names = nodes(tree.root_node()).filter_map(|node| looked_up(node, text));
    Some(names.filter_map(|name| built(name, text)).collect())
}

/// The expression that names what a node looks up: the argument of `getattr` or the key of
/// `globals()[…]` and `x.__dict__[…]`.
fn looked_up<'t>(node: Node<'t>, text: &str) -> Option<Node<'t>> {
    let spelled = |field: &str| {
        node.child_by_field_name(field)
            .and_then(|part| text.get(part.byte_range()))
    };
    match node.kind() {
        "call" => {
            let function = spelled("function")?;
            let (_, argument) = LOOKUPS.iter().find(|(name, _)| *name == function)?;
            children(node.child_by_field_name("arguments")?)
                .into_iter()
                .filter(|part| part.kind() != "comment")
                .nth(*argument)
        }
        "subscript" => {
            let table = spelled("value")?;
            (["globals()", "locals()"].contains(&table) || table.starts_with("vars(") || table.ends_with("__dict__"))
                .then(|| node.child_by_field_name("subscript"))
                .flatten()
        }
        _ => None,
    }
}

fn built(name: Node<'_>, text: &str) -> Option<Built> {
    let mut parts = Vec::new();
    collect(name, text, &mut parts);
    let written = |part: Option<&Option<String>>| part.cloned().flatten().unwrap_or_default();
    let (start, end) = (written(parts.first()), written(parts.last()));
    (parts.iter().any(Option::is_none) && !(start.is_empty() && end.is_empty())).then(|| Built {
        at: name.start_byte(),
        start,
        end,
    })
}

/// The parts of a built name in order: the text of each written part, and `None` for a part that
/// only running the code gives.
fn collect(node: Node<'_>, text: &str, parts: &mut Vec<Option<String>>) {
    let operand = |field: &str| node.child_by_field_name(field);
    match node.kind() {
        "string" => parts.extend(
            children(node)
                .into_iter()
                .filter(|part| matches!(part.kind(), "string_content" | "interpolation"))
                .map(|part| {
                    (part.kind() == "string_content")
                        .then(|| text.get(part.byte_range()).map(str::to_owned))
                        .flatten()
                }),
        ),
        "binary_operator" if operand("operator").is_some_and(|sign| sign.kind() == "+") => {
            for side in ["left", "right"].into_iter().filter_map(operand) {
                collect(side, text, parts);
            }
        }
        _ => parts.push(None),
    }
}

#[cfg(test)]
mod tests {
    use super::{built_names, mentioned_in_a_sentence, named_in_strings, reads_own_names};

    #[test]
    fn a_module_that_reads_its_namespace_as_a_whole_may_use_every_name_it_declares() {
        for read in [
            "for value in globals().values():\n    print(value)\n",
            "names = [n for n in globals()]\n",
            "found = dict(vars())\n",
            "eval(text, globals())\n",
            "handler = globals()[name]\n",
            "handler = globals()[f\"{name}\"]\n",
            "getattr(a, b)\nmembers = inspect.getmembers(sys.modules[__name__])\n",
        ] {
            assert!(reads_own_names(read).is_some(), "{read}");
        }
        for other in [
            "value = globals()[\"one\"]\n",
            "value = globals()[f\"_{name}\"]\n",
            "globals()[name] = value\n",
            "module = __import__(name, globals(), locals(), [item])\n",
            "globals().update(constants)\n",
            "fields = vars(item)\n",
            "text = \"globals()\"\n",
        ] {
            assert!(reads_own_names(other).is_none(), "{other}");
        }
    }

    #[test]
    fn a_string_that_reads_as_code_names_what_it_spells_in_a_module_that_compiles_source() {
        let named = |text: &str| {
            let (line, written) = (1, text.lines().next().expect("a line"));
            let column = u32::try_from(written.find("kept").expect("the name") + 1).expect("a column");
            named_in_strings(text, std::iter::once((line, column))).expect("it parses")
        };
        let script = "x = \"    y = state.kept.ready\"\n";
        for run in ["exec(x)\n", "eval(x, {})\n", "compile(x, name, \"exec\")\n"] {
            assert_eq!(named(&format!("{script}{run}")).len(), 1, "{run}");
        }
        for other in [
            script.to_owned(),
            format!("{script}re.compile(x)\n"),
            "x = \"could not keep kept here\"\nexec(x)\n".to_owned(),
            "\"\"\"See state.kept.ready for this.\"\"\"\nexec(x)\n".to_owned(),
        ] {
            assert!(named(&other).is_empty(), "{other}");
        }
    }

    #[test]
    fn a_word_of_a_sentence_or_of_a_label_cannot_call_a_method_and_code_can() {
        let in_sentence = |text: &str| {
            let at = text.find("invoke").expect("the name");
            mentioned_in_a_sentence(text, at..at + "invoke".len())
        };
        for prose in [
            "raise E(\"Managed to invoke callback without a context\")\n",
            "echo(\"invoke subcommand\\nin subcommand\\n\")\n",
            "echo(\"message from inside invoke\")\n",
            "name = \"post-invoke-stdout\"\n",
            "log(f\"will not invoke {this}. Ever\")\n",
        ] {
            assert!(in_sentence(prose), "{prose}");
        }
        for code in [
            "run(\"invoke\")\n",
            "patch(\"pkg.mod.invoke\")\n",
            "exec(\"import m\\nm.invoke()\\n\")\n",
            "exec(\"x = invoke\")\n",
            "say(\"the {cli.invoke} of it\")\n",
            "say(\"the {invoke} of it\")\n",
            "say(\"%(invoke)s of it\")\n",
            "say(\"then call obj.invoke to go on\")\n",
            "order_by(\"-invoke\")\n",
        ] {
            assert!(!in_sentence(code), "{code}");
        }
    }

    #[test]
    fn a_string_that_is_a_name_or_a_path_names_a_symbol_and_prose_does_not() {
        let text = "\"\"\"run the job\"\"\"\ngetattr(m, \"run\")\npatch(\"pkg.mod.run\")\nlog(\"cannot run it\")\n# run\n";
        let places = [(1, 4), (2, 13), (3, 16), (4, 13), (5, 3)];
        assert_eq!(
            named_in_strings(text, places.into_iter()),
            Some(vec![(2, 13), (3, 16)])
        );
    }

    #[test]
    fn a_name_built_for_a_lookup_may_be_only_a_name_with_its_written_parts() {
        let text =
            "getattr(self, \"visit_\" + kind)\nglobals()[f\"handle_{x}_event\"]\ngetattr(a, name)\ngetattr(a, \"plain\")\n";
        let found = built_names(text).expect("the text parses");
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].may_be("visit_Name") && !found[0].may_be("visit_") && !found[0].may_be("leave_Name"));
        assert!(found[1].may_be("handle_click_event") && !found[1].may_be("handle_click"));
    }
}
