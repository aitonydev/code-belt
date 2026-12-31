//! Each language that `match` names: a pattern written in one language finds the expected lines and
//! captures in a file of that language. The expected values are written from each file's source.

use code_contract::{LanguageName, MatchAnswer};

use super::{answered, ask, pattern, workspace};

/// Each grammar that `match` names parses a file of its language and answers a pattern written in
/// that language. The expected lines and captures are written from the source of each file.
fn one_pattern_in_one_file(language: LanguageName, file: &str, text: &str, pattern_text: &str) -> MatchAnswer {
    let root = workspace(&[(file, text)]);
    answered(ask(&root, pattern(language, pattern_text, &[]), None))
}

#[test]
fn a_bash_command_with_a_variable_argument_is_matched() {
    let value = one_pattern_in_one_file(
        LanguageName::Bash,
        "scripts/run.sh",
        "echo $HOME\nls -la\n",
        "echo $A",
    );
    let lines: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.line.as_str())
        .collect();
    assert_eq!(lines, ["echo $HOME"]);
    assert_eq!(value.matches[0].captures[0].text.as_str(), "$HOME");
}

#[test]
fn a_css_rule_with_a_metavariable_in_its_selector_is_matched() {
    let value = one_pattern_in_one_file(
        LanguageName::Css,
        "site/site.css",
        ".btn { color: red; }\n.card { color: blue; }\n",
        ".$CLS { color: red; }",
    );
    let lines: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.line.as_str())
        .collect();
    assert_eq!(lines, [".btn { color: red; }"]);
    assert_eq!(value.matches[0].captures[0].text.as_str(), "btn");
}

#[test]
fn an_html_element_with_a_metavariable_for_its_text_is_matched_in_each_place() {
    let value = one_pattern_in_one_file(
        LanguageName::Html,
        "page/index.html",
        "<p>one</p>\n<p>two</p>\n",
        "<p>$X</p>",
    );
    let texts: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.captures[0].text.as_str())
        .collect();
    assert_eq!(texts, ["one", "two"]);
}

#[test]
fn a_json_object_with_a_metavariable_for_its_value_is_matched() {
    let value = one_pattern_in_one_file(
        LanguageName::Json,
        "data/values.json",
        "{\"a\": 1}\n",
        "{\"a\": $V}",
    );
    let lines: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.line.as_str())
        .collect();
    assert_eq!(lines, ["{\"a\": 1}"]);
    assert_eq!(value.matches[0].captures[0].text.as_str(), "1");
}

#[test]
fn a_yaml_pair_with_a_metavariable_for_its_value_is_matched() {
    let value = one_pattern_in_one_file(
        LanguageName::Yaml,
        "conf/app.yaml",
        "name: alpha\nother: beta\n",
        "name: $V",
    );
    let lines: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.line.as_str())
        .collect();
    assert_eq!(lines, ["name: alpha"]);
    assert_eq!(value.matches[0].captures[0].text.as_str(), "alpha");
}

#[test]
fn an_sql_statement_is_matched_in_each_place_it_occurs() {
    let value = one_pattern_in_one_file(
        LanguageName::Sql,
        "db/queries.sql",
        "SELECT id FROM users;\nSELECT name FROM users;\n",
        "SELECT id FROM users",
    );
    let lines: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.line.as_str())
        .collect();
    assert_eq!(lines, ["SELECT id FROM users;"]);
}

#[test]
fn a_markdown_heading_of_one_level_is_matched_and_a_deeper_one_is_not() {
    let value = one_pattern_in_one_file(
        LanguageName::Markdown,
        "docs/README.md",
        "# Title\n\nbody\n\n## Sub\n",
        "# $T",
    );
    let lines: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.line.as_str())
        .collect();
    assert_eq!(lines, ["# Title"]);
    assert_eq!(value.matches[0].captures[0].text.as_str(), "Title");
}

#[test]
fn a_jsx_pattern_of_typescript_matches_the_tsx_files_and_holds_nothing_against_the_ts_files() {
    let root = workspace(&[
        (
            "src/App.tsx",
            "export const App = () => <Button variant=\"x\">Save</Button>;\n",
        ),
        ("src/lib.ts", "export const one = 1;\n"),
    ]);
    let value = answered(ask(
        &root,
        pattern(LanguageName::TypeScript, "<Button $$$P>$$$C</Button>", &[]),
        None,
    ));
    let files: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.span.file().as_str())
        .collect();
    assert_eq!(files, ["src/App.tsx"]);
}
