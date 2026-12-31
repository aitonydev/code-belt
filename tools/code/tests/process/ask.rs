//! `code-belt ask` through the executable: each line answered in order under its own heading, none
//! stopping the next, the call ending as the worst of them, and nothing written.

use std::io::Write as _;
use std::path::Path;
use std::process::{Output, Stdio};

use serde_json::Value;

use crate::asking::{command, list, path_with_tsrs, text};
use crate::serve::support::two_files;

/// One `code-belt ask` in the folder `root`, with these lines on standard input.
fn ask(root: &Path, options: &[&str], lines: &str) -> Output {
    let mut child = command()
        .arg("ask")
        .args(options)
        .current_dir(root)
        .env("PATH", path_with_tsrs())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the executable");
    child
        .stdin
        .take()
        .expect("standard input")
        .write_all(lines.as_bytes())
        .expect("write the questions");
    child.wait_with_output().expect("its ending")
}

fn printed(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn every_line_is_answered_in_order_and_the_call_ends_as_the_worst_of_them() {
    let root = two_files();
    let before = std::fs::read(root.path().join("src/greet.ts")).expect("read");
    let lines = "# the questions\nrefs src/greet.ts#greet\n\nshow --stdin --language rust\n\
        change rename src/greet.ts#greet hail --apply\nrefs src/greet.ts#absent\nfind 'line'\n";

    let output = ask(root.path(), &[], lines);
    let text = printed(&output);

    assert_eq!(output.status.code(), Some(3), "{text}");
    assert!(
        text.starts_with("incomplete: 3 of 5 questions without a complete answer\n"),
        "{text}"
    );
    let headings: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("== "))
        .collect();
    assert_eq!(
        headings,
        [
            "== refs 'src/greet.ts#greet'",
            "== show --stdin --language rust",
            "== change rename 'src/greet.ts#greet' hail --apply",
            "== refs 'src/greet.ts#absent'",
            "== find line",
        ]
    );
    assert_eq!(text.matches("\nanswered: ").count(), 2, "{text}");
    assert_eq!(text.matches("\nrefused: ").count(), 3, "{text}");
    assert_eq!(
        std::fs::read(root.path().join("src/greet.ts")).expect("read"),
        before
    );
}

#[test]
fn complete_answers_end_zero_and_an_expectation_that_fails_ends_one() {
    let root = two_files();

    let answered = ask(root.path(), &[], "find greet\nfind line\n");
    assert_eq!(answered.status.code(), Some(0), "{}", printed(&answered));
    assert!(printed(&answered).starts_with("answered: 2 questions\n"));

    let unmet = ask(
        root.path(),
        &["--json"],
        "find greet\nrefs src/greet.ts#greet --expect none\n",
    );
    let outcome: Value = serde_json::from_slice(&unmet.stdout).expect("one line of JSON");
    assert_eq!(unmet.status.code(), Some(1), "{outcome}");
    assert_eq!(outcome["kind"], "answered", "{outcome}");
    let kinds: Vec<String> = list(&outcome["value"]["parts"])
        .iter()
        .map(|part| {
            let inner: Value = serde_json::from_str(text(&part["output"])).expect("the outcome of the part");
            text(&inner["kind"]).to_owned()
        })
        .collect();
    assert_eq!(kinds, ["answered", "answered"]);
}

#[test]
fn a_request_that_cannot_be_read_is_refused_whole() {
    let root = two_files();
    for (lines, said) in [
        (
            "find greet\nfind 'line\n",
            "line 2: its quotes do not close",
        ),
        ("# nothing\n", "there is no question"),
        (&"find greet\n".repeat(33), "at most 32 questions"),
    ] {
        let output = ask(root.path(), &[], lines);
        assert_eq!(output.status.code(), Some(3), "{said}");
        assert!(printed(&output).contains(said), "{}", printed(&output));
    }
}
