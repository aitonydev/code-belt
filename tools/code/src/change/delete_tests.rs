use code_contract::{SymbolName, WorkspacePath};

use super::{Deleting, deleting};
use crate::change::splice::splice;
use crate::workspace::occurrence_at;

/// The deletion plan of the declaration of `name` in `source`, a file of `path`.
fn plan(source: &str, path: &str, name: &str) -> Deleting {
    let file = WorkspacePath::parse(path).expect("workspace path");
    let symbol = SymbolName::new(vec![name.to_owned()]).expect("symbol name");
    let start = source.find(name).expect("declaration name");
    let declaration = occurrence_at(source, start, start + name.len()).expect("occurrence");
    deleting(source, &file, &symbol, &declaration).expect("deletion plan")
}

/// The lines and columns of the start and the end of the span of a deletion.
fn corners(deletion: &Deleting) -> ((u32, u32), (u32, u32)) {
    let (start, end) = (deletion.edit.span.start(), deletion.edit.span.end());
    (
        (start.line.get(), start.column.get()),
        (end.line.get(), end.column.get()),
    )
}

#[test]
fn deletion_removes_the_syntax_node_and_its_documentation() {
    let source = "/// Keep with the declaration.\nfn unused() {}\nfn kept() {}\n";

    let deletion = plan(source, "src/lib.rs", "unused");

    assert_eq!(deletion.edit.new_text, "");
    assert_eq!(corners(&deletion), ((1, 1), (3, 1)));
}

#[test]
fn deleting_the_only_class_of_a_java_file_takes_its_javadoc_and_leaves_a_file_that_parses() {
    let source = "package p;\n\nimport java.util.Set;\n\n/**\n * A filter.\n */\nclass Gone {\n\tSet<String> names;\n}\n";

    let deletion = plan(source, "src/Gone.java", "Gone");

    assert_eq!(corners(&deletion), ((4, 1), (11, 1)));
}

#[test]
fn deleting_the_only_member_of_a_python_class_leaves_a_body_that_python_accepts() {
    let source = "class Child(Base):\n    def hook(self):\n        return 2\n\n\nx = 1\n";
    assert_eq!(plan(source, "m.py", "hook").edit.new_text, "pass");

    let source = "class Child(Base):\n    kept = 1\n\n    def hook(self):\n        return 2\n";
    assert_eq!(plan(source, "m.py", "hook").edit.new_text, "");
}

/// The text of `source` once `name` is deleted from it.
fn left(source: &str, path: &str, name: &str) -> String {
    let file = WorkspacePath::parse(path).expect("workspace path");
    let edit = plan(source, path, name).edit;
    splice(source, &file, &[edit]).expect("the edited text")
}

#[test]
fn deleting_a_declaration_leaves_the_blank_lines_that_parted_its_neighbours() {
    let between = "import './x';\n\nfunction gone() {}\n\nfunction kept() {}\n";
    assert_eq!(
        left(between, "a.js", "gone"),
        "import './x';\n\nfunction kept() {}\n"
    );
    let last = "function kept() {}\n\nfunction gone() {}\n";
    assert_eq!(left(last, "a.js", "gone"), "function kept() {}\n");
    let packed = "const kept = 1;\nconst gone = 2;\n\nrun(kept);\n";
    assert_eq!(
        left(packed, "a.js", "gone"),
        "const kept = 1;\n\nrun(kept);\n"
    );
}

#[test]
fn deleting_a_member_leaves_no_blank_line_at_the_edge_of_its_class() {
    let class = "class A {\n  first() {}\n\n  last() {}\n}\n";
    assert_eq!(left(class, "a.js", "first"), "class A {\n  last() {}\n}\n");
    assert_eq!(left(class, "a.js", "last"), "class A {\n  first() {}\n}\n");
    let python = "class A:\n    kept = 1\n\n    def gone(self):\n        return 2\n\n\nx = 1\n";
    assert_eq!(
        left(python, "m.py", "gone"),
        "class A:\n    kept = 1\n\n\nx = 1\n"
    );
}

#[test]
fn deleting_a_lone_go_spec_takes_its_keyword_and_comment_and_a_grouped_one_only_itself() {
    let source = "package p\n\n// Keeps the old name.\ntype Alias = Mux\n\nfunc kept() {}\n";
    assert_eq!(
        left(source, "a.go", "Alias"),
        "package p\n\nfunc kept() {}\n"
    );

    let source = "package p\n\ntype (\n\tFirst  = Mux\n\tSecond = Mux\n)\n";
    assert_eq!(
        left(source, "a.go", "First"),
        "package p\n\ntype (\n\tSecond = Mux\n)\n"
    );

    let source = "package p\n\nvar Unused int\n\nfunc kept() {}\n";
    assert_eq!(
        left(source, "a.go", "Unused"),
        "package p\n\nfunc kept() {}\n"
    );

    // A comment that trails the line above belongs to that line.
    let source = "package p\n\nvar first = 1 // about first\n// About it.\nfunc gone() {}\n";
    assert_eq!(
        left(source, "a.go", "gone"),
        "package p\n\nvar first = 1 // about first\n"
    );
}

#[test]
fn a_name_that_one_statement_declares_with_others_is_not_deleted_alone() {
    for (source, path, name, other) in [
        (
            "export const [first, second] = [1, 2];\n",
            "a.ts",
            "second",
            "first",
        ),
        (
            "export const { first, second } = load();\n",
            "a.ts",
            "first",
            "second",
        ),
        (
            "const first = 1,\n  second = 2;\n",
            "a.js",
            "second",
            "first",
        ),
        (
            "class A {\n  int first, second;\n}\n",
            "A.java",
            "second",
            "first",
        ),
        (
            "package p\n\nvar first, second = 1, 2\n",
            "a.go",
            "first",
            "second",
        ),
    ] {
        let file = WorkspacePath::parse(path).expect("workspace path");
        let symbol = SymbolName::new(match path {
            "A.java" => vec!["A".to_owned(), name.to_owned()],
            _ => vec![name.to_owned()],
        })
        .expect("symbol name");
        let start = source.find(name).expect("declaration name");
        let declaration = occurrence_at(source, start, start + name.len()).expect("occurrence");

        let Err(refusal) = deleting(source, &file, &symbol, &declaration) else {
            panic!("{path}: deleting {name} would remove {other}");
        };

        assert!(refusal.to_string().contains(other), "{path}: {refusal}");
    }
}
