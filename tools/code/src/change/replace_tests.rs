//! The plan of a replacement, decided before any file is written: the text is empty, does not parse,
//! does not declare one item, or names a declaration with no node of its own. A text that is right
//! gives the span it takes and the span the new text takes.

use code_contract::{ChangeRefusal, Refusal, SymbolName, WorkspacePath};

use super::{Replacing, replacing};
use crate::workspace::occurrence_at;

const SOURCE: &str = "/// Doc.\nfn target() -> u8 {\n    1\n}\n";

fn plan(source: &str, new_text: &str) -> Result<Replacing, Refusal> {
    let file = WorkspacePath::parse("src/lib.rs").expect("a path of the workspace");
    let name = SymbolName::new(vec!["target".to_owned()]).expect("a name");
    let at = source.find("target").expect("the declared name");
    let declaration = occurrence_at(source, at, at + "target".len()).expect("an occurrence");
    replacing(source, &file, &name, &declaration, new_text)
}

fn refusal(result: Result<Replacing, Refusal>) -> ChangeRefusal {
    match result {
        Err(Refusal::ChangeRefused { why }) => why,
        Err(other) => panic!("a refusal of the change, not {other:?}"),
        Ok(_) => panic!("the text was accepted"),
    }
}

#[test]
fn an_empty_or_white_space_text_is_refused_as_empty() {
    assert_eq!(
        refusal(plan(SOURCE, "")),
        ChangeRefusal::ReplacementEmpty {}
    );
    assert_eq!(
        refusal(plan(SOURCE, " \n\t")),
        ChangeRefusal::ReplacementEmpty {}
    );
}

#[test]
fn a_text_that_does_not_parse_is_refused() {
    assert!(matches!(
        refusal(plan(SOURCE, "fn target( {")),
        ChangeRefusal::ReplacementNotParsed { .. }
    ));
}

#[test]
fn a_text_with_two_declarations_is_refused_and_names_both() {
    assert_eq!(
        refusal(plan(SOURCE, "fn target() {}\nfn other() {}")),
        ChangeRefusal::ReplacementDeclarations { declared: vec!["target".to_owned(), "other".to_owned()] }
    );
}

#[test]
fn a_text_with_no_declaration_is_refused_and_names_none() {
    assert_eq!(
        refusal(plan(SOURCE, "use std::fmt;")),
        ChangeRefusal::ReplacementDeclarations { declared: Vec::new() }
    );
}

#[test]
fn a_declaration_local_to_a_body_is_refused_as_not_outlined() {
    let source = "fn outer() {\n    fn target() {}\n}\n";
    assert_eq!(
        refusal(plan(source, "fn target() {}")),
        ChangeRefusal::TargetNotOutlined { name: "target".to_owned() }
    );
}

#[test]
fn a_correct_text_takes_the_declaration_with_its_doc_comment_and_is_planned() {
    let replacing = plan(SOURCE, "fn target() -> u8 { 2 }").expect("a plan");
    assert_eq!(replacing.edit.new_text, "fn target() -> u8 { 2 }");
    let (old_start, old_end) = (replacing.old.start(), replacing.old.end());
    assert_eq!(
        (old_start.line.get(), old_start.column.get()),
        (1, 1),
        "the old span starts at the doc comment"
    );
    assert_eq!((old_end.line.get(), old_end.column.get()), (4, 2));
    let new_end = replacing.new.end();
    assert_eq!((new_end.line.get(), new_end.column.get()), (1, 24));
}

#[test]
fn a_text_written_at_the_margin_takes_the_indent_of_the_declaration() {
    let class = "class Store:\n    def copy(self):\n        return 1\n";
    let indent = super::indent_of(class, class.find("def").expect("the method"));
    let written = "def copy(self):\n    pairs = 2\n\n    return pairs";
    assert_eq!(
        super::indented(indent, written),
        "def copy(self):\n        pairs = 2\n\n        return pairs"
    );
    // The same text pasted with the indent it has in the file reads the same.
    let pasted = "    def copy(self):\n        pairs = 2\n\n        return pairs";
    assert_eq!(
        super::indented(indent, pasted),
        super::indented(indent, written)
    );
}

#[test]
fn a_text_indented_by_spaces_takes_tabs_in_a_file_indented_by_tabs() {
    let class = "class A {\n\tboolean supports(Object o) {\n\t\treturn true;\n\t}\n}\n";
    let indent = super::indent_of(class, class.find("boolean").expect("the method"));
    let written = "boolean supports(Object o) {\n    if (o == null) {\n        return false;\n    }\n    return true;\n}";
    assert_eq!(
        super::indented(indent, written),
        "boolean supports(Object o) {\n\t\tif (o == null) {\n\t\t\treturn false;\n\t\t}\n\t\treturn true;\n\t}"
    );
}

#[test]
fn a_class_at_the_margin_takes_the_tabs_of_the_class_it_replaces() {
    let text = "/**\n * Holds one.\n */\npublic class Holder {\n    int id() {\n        return 2;\n    }\n}";
    let tabbed = "/**\n * Holds one.\n */\npublic class Holder {\n\tint id() {\n\t\treturn 2;\n\t}\n}";
    let planned = plan_in_java(&["Holder"], "class ", text).expect("a plan");
    assert_eq!(planned.edit.new_text, tabbed);
}

#[test]
fn a_declaration_at_the_margin_keeps_the_text_as_written() {
    let indent = super::indent_of(SOURCE, SOURCE.find("fn").expect("the function"));
    assert_eq!(
        super::indented(indent, "fn target() -> u8 {\n    2\n}"),
        "fn target() -> u8 {\n    2\n}"
    );
}

/// Plans the replacement of the method `add` of a JavaScript class.
fn plan_of_method(new_text: &str) -> Result<Replacing, Refusal> {
    let source = "class Limiter {\n  add(job) {\n    this.jobs.push(job);\n  }\n\n  run() {}\n}\n";
    let file = WorkspacePath::parse("limiter.js").expect("a path of the workspace");
    let name = SymbolName::new(vec!["Limiter".to_owned(), "add".to_owned()]).expect("a name");
    let at = source.find("add").expect("the declared name");
    let declaration = occurrence_at(source, at, at + "add".len()).expect("an occurrence");
    replacing(source, &file, &name, &declaration, new_text)
}

#[test]
fn a_method_of_a_script_is_read_as_the_member_of_a_class() {
    let replacing = plan_of_method("add(job) {\n  this.jobs.unshift(job);\n}").expect("a plan");
    assert_eq!(
        replacing.edit.new_text,
        "add(job) {\n    this.jobs.unshift(job);\n  }"
    );
}

#[test]
fn a_method_text_that_closes_its_class_or_declares_two_members_is_refused() {
    assert!(matches!(
        refusal(plan_of_method("add(job) {}\n}\nclass Other {")),
        ChangeRefusal::ReplacementNotParsed { .. }
    ));
    assert_eq!(
        refusal(plan_of_method("add(job) {}\nstop() {}")),
        ChangeRefusal::ReplacementDeclarations { declared: vec!["add".to_owned(), "stop".to_owned()] }
    );
}

#[test]
fn a_method_text_does_not_replace_a_function_outside_a_class() {
    let source = "function target() {\n  return 1;\n}\n";
    let file = WorkspacePath::parse("lib.js").expect("a path of the workspace");
    let name = SymbolName::new(vec!["target".to_owned()]).expect("a name");
    let at = source.find("target").expect("the declared name");
    let declaration = occurrence_at(source, at, at + "target".len()).expect("an occurrence");
    let replaced = replacing(
        source,
        &file,
        &name,
        &declaration,
        "target() {\n  return 2;\n}",
    );
    assert!(matches!(
        refusal(replaced),
        ChangeRefusal::ReplacementNotParsed { .. }
    ));
}

const JAVA: &str = "import java.util.List;\n\n@Root\npublic class Holder {\n\n\t@Id\n\t@Value(1)\n\tprivate Integer id;\n\n\tpublic Holder(List<String> names) {\n\t\tthis.id = names.size();\n\t}\n\n}\n";

/// Plans the replacement of the Java declaration whose name follows `before`.
fn plan_in_java(path: &[&str], before: &str, new_text: &str) -> Result<Replacing, Refusal> {
    let file = WorkspacePath::parse("src/Holder.java").expect("a path of the workspace");
    let name = SymbolName::new(path.iter().map(|&part| part.to_owned()).collect()).expect("a name");
    let at = JAVA.find(before).expect("the text before the name") + before.len();
    let spelled = path.last().expect("a name");
    let declaration = occurrence_at(JAVA, at, at + spelled.len()).expect("an occurrence");
    replacing(JAVA, &file, &name, &declaration, new_text)
}

fn planned(result: Result<Replacing, Refusal>) -> String {
    let replacing = result.expect("a plan");
    let at = |position: code_contract::Position| {
        let count = |number: std::num::NonZeroU32| usize::try_from(number.get()).expect("a small number") - 1;
        let line_start: usize = JAVA
            .split_inclusive('\n')
            .take(count(position.line))
            .map(str::len)
            .sum();
        line_start + count(position.column)
    };
    format!(
        "{}{}{}",
        &JAVA[..at(replacing.old.start())],
        replacing.edit.new_text,
        &JAVA[at(replacing.old.end())..]
    )
}

#[test]
fn a_java_constructor_alone_is_read_as_the_member_of_a_class() {
    let after = planned(plan_in_java(
        &["Holder", "Holder"],
        "\tpublic ",
        "public Holder(List<String> names) {\n    this.id = 2;\n}",
    ));
    assert_eq!(after, JAVA.replace("names.size()", "2"));
}

#[test]
fn a_java_field_takes_its_annotations_with_it() {
    let after = planned(plan_in_java(
        &["Holder", "id"],
        "Integer ",
        "@Id\n@Value(1)\nprivate Integer id = null;",
    ));
    assert_eq!(after, JAVA.replace("Integer id;", "Integer id = null;"));
}

#[test]
fn a_java_class_takes_its_annotations_with_it() {
    let text = "@Root\npublic class Holder {\n}";
    let after = planned(plan_in_java(&["Holder"], "class ", text));
    assert_eq!(
        after,
        "import java.util.List;\n\n@Root\npublic class Holder {\n}\n"
    );
}

#[test]
fn a_class_field_of_a_script_is_read_as_the_member_of_a_class() {
    let source = "class Limiter {\n  limit = 1;\n}\n";
    let file = WorkspacePath::parse("limiter.js").expect("a path of the workspace");
    let name = SymbolName::new(vec!["Limiter".to_owned(), "limit".to_owned()]).expect("a name");
    let at = source.find("limit =").expect("the declared name");
    let declaration = occurrence_at(source, at, at + "limit".len()).expect("an occurrence");
    let replaced = replacing(source, &file, &name, &declaration, "limit = 2;").expect("a plan");
    assert_eq!(replaced.edit.new_text, "limit = 2;");
}

#[test]
fn a_name_that_one_statement_declares_with_others_is_not_replaced() {
    let source = "const [target, kept] = [1, 2];\n";
    let file = WorkspacePath::parse("pair.js").expect("a path of the workspace");
    let name = SymbolName::new(vec!["target".to_owned()]).expect("a name");
    let at = source.find("target").expect("the declared name");
    let declaration = occurrence_at(source, at, at + "target".len()).expect("an occurrence");
    assert_eq!(
        refusal(replacing(
            source,
            &file,
            &name,
            &declaration,
            "const target = 3;"
        )),
        ChangeRefusal::SharedDeclaration { name: "target".to_owned(), others: vec!["kept".to_owned()], used: Vec::new() }
    );
}

fn plan_in_go(source: &str, path: &[&str], new_text: &str) -> Result<Replacing, Refusal> {
    let file = WorkspacePath::parse("keepalive.go").expect("a path of the workspace");
    let name = SymbolName::new(path.iter().map(ToString::to_string).collect()).expect("a name");
    let last = path.last().expect("a last segment");
    let at = source.find(last).expect("the declared name");
    let declaration = occurrence_at(source, at, at + last.len()).expect("an occurrence");
    replacing(source, &file, &name, &declaration, new_text)
}

#[test]
fn a_go_method_whose_type_another_file_declares_is_replaced() {
    for receiver in ["c Cluster", "c *Cluster", "c *Cluster[T]"] {
        let source = format!(
            "package config\n\nfunc ({receiver}) Client() int {{\n\treturn 1\n}}\n\nfunc ({receiver}) Server() int {{\n\treturn 2\n}}\n"
        );
        let new_text = format!("func ({receiver}) Client() int {{\n\treturn 3\n}}");
        let planned = plan_in_go(&source, &["Cluster", "Client"], &new_text).expect("the method alone is replaced");
        assert_eq!(planned.edit.new_text, new_text);
        assert_eq!(planned.old.start().line.get(), 3);
        assert_eq!(planned.old.end().line.get(), 5);
    }
}

#[test]
fn a_go_name_that_one_spec_declares_with_others_is_not_replaced() {
    let result = plan_in_go(
        "package config\n\nvar first, second = 1, 2\n",
        &["first"],
        "var first = 3",
    );
    assert_eq!(
        refusal(result),
        ChangeRefusal::SharedDeclaration { name: "first".to_owned(), others: vec!["second".to_owned()], used: Vec::new() }
    );
}
