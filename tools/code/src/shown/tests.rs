use std::num::NonZeroU32;

use code_contract::{Lines, WorkspacePath};

use super::declaration::signature;
use super::text::Text;

fn lines(first: u32, last: u32) -> Lines {
    Lines { first: NonZeroU32::new(first).expect("a line"), last: NonZeroU32::new(last).expect("a line") }
}

#[test]
fn the_source_of_lines_is_those_lines_as_the_file_holds_them() {
    let file = WorkspacePath::parse("src/case.ts").expect("a path");
    let text = Text::new(&file, "one\r\ntwo\nthree\n");
    assert_eq!(text.source(lines(1, 2)), "one\r\ntwo");
    assert_eq!(text.source(lines(3, 3)), "three");
    // A stretch that ends with a line ending ends on the line of that ending.
    assert_eq!(text.lines((0, 9)), lines(1, 2));
    assert_eq!(text.lines((9, 15)), lines(3, 3));
}

#[test]
fn the_source_that_show_prints_holds_no_credential() {
    // A synthetic GitHub token, made at run time so that this file holds no token for the scan.
    let token = format!("ghp_{}", "k3".repeat(18));
    let file = WorkspacePath::parse("src/case.ts").expect("a path");
    let held = format!("const a = 1;\nconst key = \"{token}\";\nconst b = 2;\n");
    let text = Text::new(&file, &held);
    assert_eq!(
        text.source(lines(1, 3)),
        "const a = 1;\nconst key = \"[REDACTED:GITHUB_TOKEN]\";\nconst b = 2;"
    );
}

#[test]
fn a_signature_redacts_credentials_before_it_is_capped() {
    let token = format!("ghp_{}", "k3".repeat(18));
    let head = format!("export const key = \"{token}\";");
    let shown = signature(&head).expect("a signature");
    assert!(
        !shown.as_str().contains(&token),
        "a signature disclosed the synthetic credential"
    );
    assert_eq!(
        shown.as_str(),
        "export const key = \"[REDACTED:GITHUB_TOKEN]\";"
    );
}

#[test]
fn a_capped_signature_redacts_before_truncating() {
    let token = format!("ghp_{}", "k3".repeat(18));
    let head = format!("export const {} = \"{token}\";", "x".repeat(203));
    let shown = signature(&head).expect("a signature");
    assert!(
        !shown.as_str().contains("ghp_"),
        "a capped signature disclosed a credential prefix"
    );
    assert_eq!(
        shown.as_str(),
        format!("export const {} = \"[REDACTED:GITHUB_TO…", "x".repeat(203))
    );
}

#[test]
fn a_long_head_keeps_its_start_within_the_cap() {
    let long = "x".repeat(300);
    let cut = signature(&long).expect("a line text");
    assert_eq!(cut.as_str().chars().count(), 240);
    assert!(cut.as_str().ends_with('…'));
    assert_eq!(
        signature("function f()").expect("short").as_str(),
        "function f()"
    );
}
