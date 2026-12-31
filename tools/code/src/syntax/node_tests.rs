//! The declaration spans of a replacement: a doc comment or an attribute directly above a
//! declaration belongs to it, unless a blank line or another comment separates them.

use code_contract::WorkspacePath;

use super::{declaration_span, declared_alone, parses_cleanly};

fn file(name: &str) -> WorkspacePath {
    WorkspacePath::parse(name).expect("a path of the workspace")
}

/// The text of the span of the declaration of `target` in a file of `name`.
fn spanned(text: &str, name: &str) -> String {
    let at = text.find("target").expect("the declared name");
    let span = declaration_span(text, &file(name), at).expect("an outlined declaration");
    text[span].to_owned()
}

#[test]
fn a_doc_comment_and_attributes_directly_above_a_rust_item_belong_to_it() {
    let text = "/// Adds.\n#[inline]\n#[must_use]\npub fn target() {}\n";
    assert_eq!(
        spanned(text, "src/lib.rs"),
        "/// Adds.\n#[inline]\n#[must_use]\npub fn target() {}"
    );
}

#[test]
fn a_blank_line_or_a_plain_comment_separates_a_rust_doc_comment_from_its_item() {
    assert_eq!(
        spanned("/// Detached.\n\npub fn target() {}\n", "src/lib.rs"),
        "pub fn target() {}"
    );
    assert_eq!(
        spanned("/// Doc.\n// plain\nfn target() {}\n", "src/lib.rs"),
        "fn target() {}"
    );
}

#[test]
fn an_inner_doc_comment_of_a_rust_module_is_never_attached_to_its_item() {
    assert_eq!(
        spanned("//! Module.\n/// Outer.\nfn target() {}\n", "src/lib.rs"),
        "/// Outer.\nfn target() {}"
    );
}

#[test]
fn the_doc_comment_of_a_method_is_attached_within_its_type() {
    let text = "impl Holder {\n    /// Method.\n    fn target(&self) {}\n}\n";
    assert_eq!(
        spanned(text, "src/lib.rs"),
        "/// Method.\n    fn target(&self) {}"
    );
}

#[test]
fn a_jsdoc_comment_directly_above_a_typescript_declaration_belongs_to_it() {
    assert_eq!(
        spanned("/** Adds. */\nexport function target() {}\n", "src/api.ts"),
        "/** Adds. */\nexport function target() {}"
    );
}

#[test]
fn a_decorator_directly_above_a_typescript_class_belongs_to_it() {
    assert_eq!(
        spanned("@sealed\nexport class target {}\n", "src/api.ts"),
        "@sealed\nexport class target {}"
    );
    assert_eq!(
        spanned(
            "/** Doc. */\n@sealed\nexport class target {}\n",
            "src/api.ts"
        ),
        "/** Doc. */\n@sealed\nexport class target {}"
    );
}

#[test]
fn a_blank_line_separates_a_typescript_decorator_from_its_class() {
    assert_eq!(
        spanned("@sealed\n\nexport class target {}\n", "src/api.ts"),
        "export class target {}"
    );
}

#[test]
fn a_blank_line_or_a_plain_comment_separates_a_typescript_jsdoc_from_its_declaration() {
    assert_eq!(
        spanned(
            "/** Detached. */\n\nexport function target() {}\n",
            "src/api.ts"
        ),
        "export function target() {}"
    );
    assert_eq!(
        spanned(
            "/** Doc. */\n// plain\nfunction target() {}\n",
            "src/api.ts"
        ),
        "function target() {}"
    );
    assert_eq!(
        spanned("/* not a jsdoc */\nfunction target() {}\n", "src/api.ts"),
        "function target() {}"
    );
}

#[test]
fn a_text_parses_cleanly_only_when_it_has_no_syntax_error() {
    assert!(parses_cleanly("fn ok() {}", &file("src/lib.rs")));
    assert!(!parses_cleanly("fn broken( {", &file("src/lib.rs")));
    assert!(parses_cleanly("const ok = 1;", &file("src/api.ts")));
    assert!(!parses_cleanly("const broken = ;", &file("src/api.ts")));
}

#[test]
fn a_text_parses_in_the_grammar_of_its_own_language() {
    for (path, valid, broken) in [
        ("pkg/a.py", "def a():\n    return 3\n", "def a(:\n"),
        (
            "src/A.java",
            "class A { int a() { return 3; } }",
            "class A { int a( { }",
        ),
        (
            "pkg/a.go",
            "package pkg\n\nfunc A() int { return 3 }\n",
            "package pkg\nfunc A( {\n",
        ),
        ("lib/a.rb", "def a\n  3\nend\n", "def a(\n"),
    ] {
        assert!(parses_cleanly(valid, &file(path)), "{path}: {valid}");
        assert!(!parses_cleanly(broken, &file(path)), "{path}: {broken}");
    }
}

#[test]
fn a_java_go_python_or_ruby_text_is_judged_by_its_own_grammar() {
    assert!(parses_cleanly(
        "package p;\nclass Gone {}\n",
        &file("src/Gone.java")
    ));
    assert!(parses_cleanly(
        "package p;\n\nimport java.util.Set;\n",
        &file("src/Gone.java")
    ));
    assert!(!parses_cleanly("class Gone {", &file("src/Gone.java")));
    assert!(parses_cleanly("package p\n", &file("p/gone.go")));
    assert!(!parses_cleanly("package p\nfunc (", &file("p/gone.go")));
    assert!(parses_cleanly("import os\n", &file("p/gone.py")));
    assert!(!parses_cleanly("def broken(:\n", &file("p/gone.py")));
    assert!(parses_cleanly("require 'a'\n", &file("p/gone.rb")));
    assert!(!parses_cleanly("def broken(\n", &file("p/gone.rb")));
}

#[test]
fn a_javadoc_comment_directly_above_a_java_declaration_belongs_to_it() {
    assert_eq!(
        spanned(
            "/** Adds. */\n@Deprecated\nclass target {}\n",
            "src/Gone.java"
        ),
        "/** Adds. */\n@Deprecated\nclass target {}"
    );
    assert_eq!(
        spanned(
            "package p;\n\nimport java.util.Set;\n\n/**\n * A filter.\n */\nclass target implements Filter {\n\tprivate final Set<String> names;\n}\n",
            "src/Gone.java"
        ),
        "/**\n * A filter.\n */\nclass target implements Filter {\n\tprivate final Set<String> names;\n}"
    );
    assert_eq!(
        spanned(
            "class Holder {\n\t/**\n\t * Adds.\n\t */\n\tvoid target() {}\n}\n",
            "src/Holder.java"
        ),
        "/**\n\t * Adds.\n\t */\n\tvoid target() {}"
    );
}

#[test]
fn a_blank_line_or_a_plain_comment_separates_a_java_javadoc_from_its_declaration() {
    assert_eq!(
        spanned("/** Detached. */\n\nclass target {}\n", "src/Gone.java"),
        "class target {}"
    );
    assert_eq!(
        spanned("/** Doc. */\n// plain\nclass target {}\n", "src/Gone.java"),
        "class target {}"
    );
    assert_eq!(
        spanned("/* Plain. */\nclass target {}\n", "src/Gone.java"),
        "class target {}"
    );
}

#[test]
fn the_items_of_a_text_are_named_in_order() {
    assert_eq!(
        declared_alone("fn a() {}\nstruct B;", &file("src/lib.rs")).map(|declared| declared.names),
        Some(vec!["a".to_owned(), "B".to_owned()])
    );
    assert_eq!(
        declared_alone(
            "export function a() {}\nexport const b = 1;",
            &file("src/api.ts")
        )
        .map(|declared| declared.names),
        Some(vec!["a".to_owned(), "b".to_owned()])
    );
}
