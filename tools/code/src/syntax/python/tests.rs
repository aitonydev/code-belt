use code_contract::WorkspacePath;

use super::super::outline::{Item, outline};
use super::identifier_at;

#[test]
fn python_place_uses_the_identifier_node_and_marks_an_import_binding() {
    let source = "from store import total as úsalo\núsalo()  # úsalo\n'úsalo'\n";
    let offsets: Vec<_> = source
        .match_indices("úsalo")
        .map(|(byte, _)| byte)
        .collect();
    let imported = identifier_at(source, offsets[0])
        .expect("valid source")
        .expect("import");
    let call = identifier_at(source, offsets[1])
        .expect("valid source")
        .expect("call");
    assert_eq!(source.get(imported.bytes), Some("úsalo"));
    assert_eq!(source.get(call.bytes), Some("úsalo"));
    assert!(imported.in_import);
    assert!(!call.in_import);
    for offset in &offsets[2..] {
        assert!(
            identifier_at(source, *offset)
                .expect("valid source")
                .is_none()
        );
    }
}

const SAMPLE: &str = "\
import os

LIMIT = 3

def area(width, height):
    return width * height

@cache
def cached(key):
    return key

class Mailer(Base):
    retries = 2

    def send(self, to):
        return to

def _private():
    pass
";

/// One line per declaration, with its members indented under it: the kind, the name and the head.
fn lines(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .flat_map(|item| {
            let mut out = vec![format!("{:?} {} | {}", item.kind, item.name, item.head)];
            out.extend(
                lines(&item.members)
                    .into_iter()
                    .map(|member| format!("  {member}")),
            );
            out
        })
        .collect()
}

#[test]
fn the_grammar_has_every_kind_and_field_that_the_reader_names() {
    let language: tree_sitter::Language = tree_sitter_python::LANGUAGE.into();
    for kind in [
        "module",
        "function_definition",
        "class_definition",
        "decorated_definition",
        "if_statement",
        "elif_clause",
        "else_clause",
        "expression_statement",
        "assignment",
        "identifier",
        "block",
    ] {
        assert_ne!(language.id_for_node_kind(kind, true), 0, "{kind}");
    }
    for field in ["name", "body", "definition", "left"] {
        assert!(language.field_id_for_name(field).is_some(), "{field}");
    }
}

#[test]
fn a_module_outline_includes_definitions_from_every_conditional_branch() {
    let source = "\
if platform == \"first\":
    def open_resource(path):
        return path
elif platform == \"second\":
    def open_resource(path):
        return path
else:
    def open_resource(path):
        return path
";
    let file = WorkspacePath::parse("compat.py").expect("a file");

    let outline = outline(source, &file).expect("the conditional parses");

    assert_eq!(
        outline
            .items
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        ["open_resource", "open_resource", "open_resource"]
    );
}

#[test]
fn a_python_file_outlines_its_functions_classes_and_bindings_with_their_members() {
    let file = WorkspacePath::parse("scripts/run.py").expect("a path");
    let outline = outline(SAMPLE, &file).expect("the sample parses");
    assert_eq!(
        lines(&outline.items),
        [
            "Variable LIMIT | LIMIT",
            "Function area | def area(width, height):",
            "Function cached | def cached(key):",
            "Class Mailer | class Mailer(Base):",
            "  Property retries | retries",
            "  Method send | def send(self, to):",
            "Function _private | def _private():",
        ]
    );
    assert!(outline.items.iter().all(|item| !item.exported));
}

#[test]
fn a_decorated_function_spans_its_decorator() {
    let file = WorkspacePath::parse("scripts/run.py").expect("a path");
    let outline = outline(SAMPLE, &file).expect("the sample parses");
    let cached = outline
        .items
        .iter()
        .find(|item| item.name == "cached")
        .expect("cached is outlined");
    assert!(SAMPLE[cached.node.0..cached.node.1].starts_with("@cache\n"));
}

#[test]
fn a_python_file_that_cannot_be_parsed_has_no_outline_and_not_an_empty_one() {
    let file = WorkspacePath::parse("scripts/broken.py").expect("a path");
    assert!(outline("def broken(:\n", &file).is_none());
}

#[test]
fn a_registering_decorator_is_kept_and_a_transforming_one_is_not() {
    let source = "import typing as t\n\n@hooks.register(\"menu\")\ndef menu(items):\n    pass\n\n\
                  class Page:\n    @property\n    def title(self):\n        return 1\n\n    @title.setter\n    def title(self, value):\n        pass\n\n\
                  @admin.register(Page)\nclass PageAdmin:\n    def label(self):\n        return 2\n\n\
                  @contextlib.contextmanager\ndef opened(path):\n    yield path\n\n\
                  @t.overload\ndef read(path): ...\n";
    let file = WorkspacePath::parse("hooks.py").expect("a file");
    let decorators = outline(source, &file).expect("an outline").decorators;
    let name_at = |name: &str| source.find(name).expect("a declared name");
    let decorator_at = |text: &str| source.find(text).expect("a decorator");
    assert_eq!(
        decorators.get(&name_at("menu(")),
        Some(&vec![decorator_at("@hooks")])
    );
    assert_eq!(
        decorators.get(&name_at("label")),
        Some(&vec![decorator_at("@admin")])
    );
    assert_eq!(
        decorators.get(&name_at("PageAdmin")),
        Some(&vec![decorator_at("@admin")])
    );
    assert!(
        !decorators.contains_key(&name_at("title(")),
        "{decorators:?}"
    );
    assert!(
        !decorators.contains_key(&name_at("opened")),
        "{decorators:?}"
    );
    assert!(
        !decorators.contains_key(&name_at("read(")),
        "{decorators:?}"
    );
    assert_eq!(decorators.len(), 3, "{decorators:?}");
}

#[test]
fn a_module_is_imported_only_when_an_import_statement_names_it() {
    use super::imports_module;
    assert!(imports_module(
        "from app.management.commands import reset_demo\n",
        "reset_demo"
    ));
    assert!(imports_module(
        "import app.commands.reset_demo as r\n",
        "reset_demo"
    ));
    assert!(imports_module(
        "from .reset_demo import Command\n",
        "reset_demo"
    ));
    assert!(!imports_module(
        "call_command(\"reset_demo\")\n",
        "reset_demo"
    ));
    assert!(!imports_module(
        "from app import reset_demos\n",
        "reset_demo"
    ));
}

#[test]
fn each_import_is_read_at_the_name_of_the_module_it_imports() {
    use super::import_modules;
    let source = "import os\nimport app.models as m, app.views\nfrom .compat import Mapping\nfrom ..core.utils import run\nfrom . import _types, hooks as h\nfrom app import settings\n\ndef local():\n    import json\n";
    let read: Vec<&str> = import_modules(source)
        .expect("the text parses")
        .into_iter()
        .map(|at| &source[at])
        .collect();
    assert_eq!(
        read,
        [
            "os", "models", "views", "compat", "utils", "_types", "hooks", "app", "json"
        ]
    );
}

#[test]
fn an_export_is_listed_where_the_module_lists_it_and_bound_where_the_module_binds_it() {
    let text = "from .a import one, two as three\nimport four.five\n__all__ = [\"one\", 'three']\n__all__ += (\"six\",)\nsix = 1\n\ndef seven(eight):\n    nine = one\n    __all__ = [\"ten\"]\n\nclass Eleven:\n    twelve = 2\nother = [\"one\"]\n";
    let found = super::exports(text).expect("the text parses");
    let listed: Vec<&str> = found
        .listed
        .iter()
        .map(|range| &text[range.clone()])
        .collect();
    assert_eq!(listed, ["one", "three", "six"]);
    let bound: Vec<&str> = found
        .bound
        .iter()
        .map(|start| {
            text[*start..]
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(
        bound,
        ["one", "three", "__all__", "six", "seven", "Eleven", "other"]
    );
}
