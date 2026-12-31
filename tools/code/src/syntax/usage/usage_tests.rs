use code_contract::{Usage, WorkspacePath};

use super::usages;

/// The usage at the first place where `needle` starts on `line`, read off the text by hand.
fn at(text: &str, line: usize, needle: &str) -> Option<Usage> {
    let found = usages(text, &WorkspacePath::parse("src/case.ts").expect("a path")).expect("the text parses");
    let start: usize = text
        .split_inclusive('\n')
        .take(line - 1)
        .map(str::len)
        .sum();
    let column = text.lines().nth(line - 1)?.find(needle)?;
    found.get(&(start + column)).copied()
}

#[test]
fn each_place_has_the_usage_that_its_node_names() {
    let text = "\
import { greet, other as renamed } from './named';
import fallback from './default';
export { greet as hello } from './named';
export { local };
const local = greet('x') + renamed() + api.greet() + new Thing().size;
let held: Shape = local;
const { greet: borrowed } = api;
";
    assert_eq!(at(text, 1, "greet"), Some(Usage::Import));
    assert_eq!(at(text, 1, "other"), Some(Usage::ImportUnderAnotherName));
    assert_eq!(at(text, 1, "renamed"), Some(Usage::AliasBinding));
    assert_eq!(at(text, 2, "fallback"), Some(Usage::AliasBinding));
    assert_eq!(at(text, 3, "greet"), Some(Usage::ReExport));
    assert_eq!(at(text, 3, "hello"), Some(Usage::ReExport));
    assert_eq!(at(text, 4, "local"), Some(Usage::Export));
    assert_eq!(at(text, 5, "greet"), Some(Usage::Call));
    assert_eq!(at(text, 5, "renamed"), Some(Usage::Call));
    assert_eq!(at(text, 5, "Thing"), Some(Usage::Construct));
    assert_eq!(at(text, 6, "Shape"), Some(Usage::Type));
    assert_eq!(at(text, 7, "borrowed"), Some(Usage::AliasBinding));
    // A read is no node that this reader names: it is `other` in an answer.
    assert_eq!(at(text, 6, "local"), None);
    assert_eq!(at(text, 5, "size"), None);
}

#[test]
fn the_uses_population_holds_identifiers_in_nested_bodies_and_no_comments_or_strings() {
    let source = "function run(arg: number) { return (() => api.call(arg))(); } // ignored\nconst s = 'ignored';";
    let file = WorkspacePath::parse("src/case.ts").expect("a path");
    let got: Vec<(&str, bool)> = super::identifiers(source, &file)
        .expect("the text parses")
        .iter()
        .map(|id| (&source[id.start..id.end], id.declares))
        .collect();
    assert_eq!(
        got,
        [
            ("run", true),
            ("arg", true),
            ("api", false),
            ("call", false),
            ("arg", false),
            ("s", true)
        ]
    );
}

#[test]
fn a_member_that_is_called_is_a_call() {
    let text = "api.greet();\n";
    assert_eq!(at(text, 1, "greet"), Some(Usage::Call));
    assert_eq!(at(text, 1, "api"), None);
}
