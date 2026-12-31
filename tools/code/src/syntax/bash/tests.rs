use code_contract::WorkspacePath;

use super::super::outline::outline;

const SAMPLE: &str = "\
#!/usr/bin/env bash
GREETING=hello
greet() {
  echo \"$GREETING\"
}
function deploy {
  echo deploy
}
";

#[test]
fn the_grammar_has_every_kind_and_field_that_the_reader_names() {
    let language: tree_sitter::Language = tree_sitter_bash::LANGUAGE.into();
    for kind in ["program", "function_definition", "variable_assignment"] {
        assert_ne!(language.id_for_node_kind(kind, true), 0, "{kind}");
    }
    for field in ["name", "body"] {
        assert!(language.field_id_for_name(field).is_some(), "{field}");
    }
}

#[test]
fn a_bash_script_outlines_its_variables_and_both_forms_of_function() {
    let file = WorkspacePath::parse("scripts/deploy.sh").expect("a path");
    let outline = outline(SAMPLE, &file).expect("the sample parses");
    let heads: Vec<(&str, String, &str)> = outline
        .items
        .iter()
        .map(|item| {
            (
                item.name.as_str(),
                format!("{:?}", item.kind),
                item.head.as_str(),
            )
        })
        .collect();
    assert_eq!(
        heads,
        vec![
            ("GREETING", "Variable".to_owned(), "GREETING"),
            ("greet", "Function".to_owned(), "greet()"),
            ("deploy", "Function".to_owned(), "function deploy"),
        ]
    );
}

#[test]
fn a_bash_script_that_cannot_be_parsed_has_no_outline_and_not_an_empty_one() {
    let file = WorkspacePath::parse("scripts/broken.sh").expect("a path");
    assert!(outline("if true; then\n", &file).is_none());
}

#[test]
fn exclude_only_whole_names_absent_from_the_shell_body() {
    let may = |text| super::may_name(text, "get");
    assert!(!may(
        "#!/bin/sh\n# https://example.org/path-get\nrunner <target>\n"
    ));
    assert!(may("# get\nget() {\n"));
    assert!(may("cat <<EOF\n# get\nEOF\n"));
    assert!(may("echo '$get'\n"));
    assert!(may("if true; then get\n"));
    assert!(may("g\\\net\n"));
}

#[test]
fn a_continuation_before_indentation_cannot_join_identifier_fragments() {
    assert!(!super::may_name("echo target \\\n  | sort\n", "get"));
    assert!(super::may_name("echo target \\\n  | get\n", "get"));
    assert!(super::may_name("echo g\\\net\n", "get"));
    assert!(super::may_name("echo g\\et\n", "get"));
}

#[test]
fn text_outside_the_name_cannot_spell_it() {
    let may = |text| super::may_name(text, "finalizeIssue");
    assert!(
        !may("echo \"✅ built\"\n"),
        "an emoji cannot make an ASCII name"
    );
    assert!(
        !may("echo \"done\\n\" | sed 's/\\./_/'\n"),
        "escapes that decode to other text"
    );
    assert!(
        may("printf '\\x66inalizeIssue'\n"),
        "a hex escape can make the name"
    );
    assert!(
        may("echo $'\\u0066inalizeIssue'\n"),
        "a unicode escape can make the name"
    );
    assert!(
        may("echo fin\\alizeIssue\n"),
        "an escaped letter stands for itself"
    );
    assert!(
        may("echo ✅; finalizeIssue\n"),
        "a script that spells the name stays a candidate"
    );
}
