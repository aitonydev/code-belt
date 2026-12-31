//! The block form: each verb as written, each way it refuses, and the proof that a body holding the
//! form's own marks is never read as something else.

use std::num::NonZeroU32;

use code_contract::{BatchEdit, Selector, SymbolName, WorkspacePath};

use super::edits;

fn path(text: &str) -> WorkspacePath {
    WorkspacePath::parse(text).expect("a path")
}

fn declaration(file: &str, name: &str, line: Option<u32>) -> Selector {
    Selector::Symbol {
        file: path(file),
        name: SymbolName::new(name.split('.').map(str::to_owned).collect()).expect("a name"),
        line: line.and_then(NonZeroU32::new),
    }
}

fn swap(file: &str, old: &str, new: &str) -> BatchEdit {
    BatchEdit::Swap { file: path(file), old: old.to_owned(), new: new.to_owned(), count: None }
}

#[test]
fn each_verb_reads_its_target_options_and_body() {
    let input = "\n<<<<<<< swap a b.md count=2\n  one\n\n=======\ntwo\\n\n>>>>>>>\n\
        <<<<<<< replace src/a.rs#Holder.run line=12\nfn run() {}\n>>>>>>>\n\
        <<<<<<< before src/a.rs#f\n#[cold]\n>>>>>>>\n\
        <<<<<<< after src/a.rs#f\n\nfn g() {}\n\n>>>>>>>\n\
        <<<<<<< create new.txt\nline\n>>>>>>>\n\n<<<<<<< create empty.txt\n>>>>>>>\n\
        <<<<<<< delete old.rs\n>>>>>>>\nend 7\n\n";
    let expected = [
        BatchEdit::Swap {
            file: path("a b.md"),
            old: "  one\n".to_owned(),
            new: "two\\n".to_owned(),
            count: NonZeroU32::new(2),
        },
        BatchEdit::Replace { target: declaration("src/a.rs", "Holder.run", Some(12)), text: "fn run() {}".to_owned() },
        BatchEdit::InsertBefore { target: declaration("src/a.rs", "f", None), text: "#[cold]".to_owned() },
        BatchEdit::InsertAfter { target: declaration("src/a.rs", "f", None), text: "\nfn g() {}\n".to_owned() },
        BatchEdit::Create { file: path("new.txt"), contents: "line\n".to_owned() },
        BatchEdit::Create { file: path("empty.txt"), contents: String::new() },
        BatchEdit::Delete { file: path("old.rs") },
    ];
    assert_eq!(edits(input), Ok(expected.to_vec()));
}

#[test]
fn input_that_is_not_the_form_is_refused_with_its_line() {
    let cases = [
        ("", "cut off"),
        ("<<<<<<< swap a\nx\n=======\ny\n>>>>>>>\n", "cut off"),
        (
            "<<<<<<< swap a\nx\n=======\ny\nend 1\n",
            "line 1: this block has no closing line",
        ),
        (
            "<<<<<<< swap a\nx\n=======\ny\n>>>>>>>\nend 2\n",
            "holds 1 blocks",
        ),
        (
            "<<<<<<< swap a\nx\n>>>>>>>\nend 1\n",
            "exactly one line `=======`",
        ),
        (
            "<<<<<<< swap a\n=======\n<<<<<<< create b\n>>>>>>>\nend 2\n",
            "line 3: a block opens",
        ),
        ("<<< swap a\nx\n>>>\nend 1\n", "line 1: expected a block"),
        ("<<<<<<< move a\n>>>>>>>\nend 1\n", "`move` is no verb"),
        ("<<<<<<< replace a.rs\n>>>>>>>\nend 1\n", "path#Name"),
        (
            "<<<<<<< create a count=2\n>>>>>>>\nend 1\n",
            "takes no count=",
        ),
        ("<<<<<<< delete a\nx\n>>>>>>>\nend 1\n", "takes no body"),
        ("<<<<<<< delete /etc/passwd\n>>>>>>>\nend 1\n", "line 1"),
        (
            "<<<<<<< delete a\n>>>>>>>\n<<<<< delete b\n>>>>>\nend 2\n",
            "one input uses one length",
        ),
        (
            "<<<<<<< delete a\n>>>>>>>\nend 1\nmore\n",
            "text follows `end`",
        ),
        ("some text\n", "line 1: expected a block"),
    ];
    for (input, reason) in cases {
        let refused = edits(input).expect_err(input);
        assert!(refused.contains(reason), "{input:?}: {refused}");
    }
}

/// The lines that could confuse a reader of the form: its own marks, a header, and the last line.
const MARKS: [&str; 6] = ["a", "====", ">>>>", "<<<< swap f", "end 1", "end 2"];

/// Every body of up to two of the marks.
fn bodies() -> Vec<String> {
    let one = MARKS.iter().map(|mark| (*mark).to_owned());
    let two = MARKS
        .iter()
        .flat_map(|first| MARKS.iter().map(move |second| format!("{first}\n{second}")));
    one.chain(two).collect()
}

/// The block form of two swaps with fences of four.
fn encoded(first: (&str, &str), second: (&str, &str)) -> String {
    let block = |(old, new): (&str, &str)| format!("<<<< swap f\n{old}\n====\n{new}\n>>>>\n");
    format!("{}{}end 2\n", block(first), block(second))
}

/// Two swaps in each order, one of them holding any two bodies, with the input that writes them.
fn inputs(bodies: &[String]) -> impl Iterator<Item = (String, Vec<BatchEdit>)> + '_ {
    let pairs = bodies
        .iter()
        .flat_map(|old| bodies.iter().map(move |new| (old.as_str(), new.as_str())));
    pairs.flat_map(|held| {
        [(held, ("p", "q")), (("p", "q"), held)].map(|(first, second)| {
            let written = vec![swap("f", first.0, first.1), swap("f", second.0, second.1)];
            (encoded(first, second), written)
        })
    })
}

fn holds_no_mark(body: &str) -> bool {
    body.lines()
        .all(|line| line != "====" && line != ">>>>" && line != "<<<< swap f")
}

/// Whatever the bodies hold, the form reads as written or is refused: never as other edits.
#[test]
fn a_body_that_holds_a_mark_is_read_as_written_or_refused() {
    let bodies = bodies();
    let (read, refused): (Vec<_>, Vec<_>) = inputs(&bodies)
        .map(|(input, written)| (edits(&input), written, input))
        .partition(|(found, ..)| found.is_ok());
    for (found, written, input) in &read {
        assert_eq!(found.as_ref(), Ok(written), "{input:?}");
    }
    let clean = bodies.iter().filter(|body| holds_no_mark(body)).count();
    assert!(
        read.len() >= 2 * clean * clean,
        "every body without a mark of the fence is read: {} of {clean}",
        read.len()
    );
    assert_ne!(refused.len(), 0, "a body that holds a mark is refused");
}

/// Nothing in place of lines removes each of them, a blank last one too.
#[test]
fn nothing_in_place_of_lines_removes_a_blank_last_line_with_them() {
    let input = "<<<<<<< swap f\nuse a;\n\n=======\n>>>>>>>\nend 1\n";
    assert_eq!(edits(input), Ok(vec![swap("f", "use a;\n\n", "")]));
}

/// A body that holds marks of four reads as written with fences of seven.
#[test]
fn a_longer_fence_carries_the_shorter_marks() {
    let held = "<<<< swap f\n====\n>>>>\nend 1";
    let input = format!("<<<<<<< swap f\n{held}\n=======\n{held}\n>>>>>>>\nend 1\n");
    assert_eq!(edits(&input), Ok(vec![swap("f", held, held)]));
}
