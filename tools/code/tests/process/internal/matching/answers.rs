//! The answer of `match` itself: each match with its span and capture, the gaps of a file that
//! cannot be read or parsed, and the answers that are real empties, refusals or cancellations.

use ait_core::Outcome;
use code_contract::{Gap, LanguageName, Match, MatchRefusal, WorkspacePath};

use super::{answered, ask, open, pattern, workspace};

#[test]
fn every_match_of_a_rust_pattern_is_keyed_with_its_span_and_capture() {
    let root = workspace(&[(
        "src/a.rs",
        "fn f() {\n    let v = Some(1);\n    let w = Some(v);\n}\n",
    )]);
    let value = answered(ask(
        &root,
        pattern(LanguageName::Rust, "Some($VALUE)", &[]),
        None,
    ));

    let texts: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.span.file().as_str())
        .collect();
    assert_eq!(texts, ["src/a.rs", "src/a.rs"]);
    let matched: Vec<(u32, u32, &str)> = value
        .matches
        .iter()
        .map(|found| {
            (
                found.span.start().line.get(),
                found.span.start().column.get(),
                found.line.as_str(),
            )
        })
        .collect();
    assert_eq!(
        matched,
        [
            (2, 13, "    let v = Some(1);"),
            (3, 13, "    let w = Some(v);"),
        ]
    );
    let captured: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.captures[0].text.as_str())
        .collect();
    assert_eq!(captured, ["1", "v"]);
    let searched: Vec<&str> = value.searched.iter().map(WorkspacePath::as_str).collect();
    assert_eq!(searched, ["src/a.rs"]);
    assert_eq!(value.origin.program.name, "ast-grep-core");
}

#[test]
fn a_file_that_does_not_parse_is_a_gap_only_when_it_spells_the_words_of_the_pattern() {
    let root = workspace(&[
        ("src/a.rs", "fn f() { let v = Some(1); }\n"),
        ("src/b.rs", "fn broken( { Some(2)\n"),
        ("src/c.rs", "fn other( {\n"),
    ]);
    let outcome = ask(
        &root,
        pattern(LanguageName::Rust, "Some($VALUE)", &[]),
        None,
    );
    let Outcome::Incomplete { value, coverage } = outcome else {
        panic!("expected an incomplete answer, found {outcome:?}");
    };
    assert_eq!(value.matches.len(), 1);
    assert_eq!(
        value
            .searched
            .iter()
            .map(WorkspacePath::as_str)
            .collect::<Vec<_>>(),
        ["src/a.rs", "src/c.rs"]
    );
    assert_eq!(coverage.population(), 3);
    let gapped: Vec<&Gap> = coverage.gaps().iter().collect();
    assert!(matches!(
        gapped.as_slice(),
        [Gap::UnparsedFile { file, .. }] if file.as_str() == "src/b.rs"
    ));
}

#[test]
fn a_scope_with_no_file_of_the_language_is_a_real_empty_answer() {
    let root = workspace(&[("src/main.rs", "fn main() {}\n")]);
    let value = answered(ask(
        &root,
        pattern(LanguageName::TypeScript, "$A", &[]),
        None,
    ));
    assert_eq!(value.matches, []);
    assert_eq!(value.searched, []);
}

#[test]
fn a_scope_that_is_no_path_of_the_workspace_is_refused() {
    let root = workspace(&[("src/main.rs", "fn main() {}\n")]);
    let outcome = ask(
        &root,
        pattern(LanguageName::Rust, "$A", &[]),
        Some("missing"),
    );
    assert!(matches!(
        outcome,
        Outcome::Refused { refusal: MatchRefusal::ScopeNotRead { .. } }
    ));
}

#[test]
fn a_stop_before_the_first_file_cancels_the_question() {
    let root = workspace(&[("src/main.rs", "fn main() {}\n")]);
    let outcome = open(&root).match_pattern(
        &Match { expect: None, pattern: pattern(LanguageName::Rust, "$A", &[]), scope: None },
        || true,
    );
    assert!(matches!(outcome, Outcome::Cancelled {}));
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_counted_in_the_population_and_makes_the_answer_incomplete() {
    use std::os::unix::fs::PermissionsExt;
    let root = workspace(&[
        ("src/a.rs", "fn f() { let v = Some(1); }\n"),
        ("src/locked.rs", "fn g() { let w = Some(2); }\n"),
    ]);
    let locked = root.path().join("src/locked.rs");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("the file is made unreadable");
    let outcome = ask(
        &root,
        pattern(LanguageName::Rust, "Some($VALUE)", &[]),
        None,
    );
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).expect("the file is made readable again");
    let Outcome::Incomplete { value, coverage } = outcome else {
        panic!("expected an incomplete answer, found {outcome:?}");
    };
    assert_eq!(value.matches.len(), 1);
    assert_eq!(coverage.population(), 2);
    assert_eq!(coverage.gaps().len(), 1);
}

#[cfg(unix)]
#[test]
fn a_file_that_is_not_a_regular_file_is_a_gap_and_is_never_searched() {
    let root = workspace(&[("src/ok.ts", "console.log(1);\n")]);
    let fifo = root.path().join("src/bad.ts");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo did not make the FIFO");
    let outcome = ask(
        &root,
        pattern(LanguageName::TypeScript, "console.log($A)", &[]),
        None,
    );
    let Outcome::Incomplete { value, coverage } = outcome else {
        panic!("expected an incomplete answer, found {outcome:?}");
    };
    let searched: Vec<&str> = value.searched.iter().map(WorkspacePath::as_str).collect();
    assert_eq!(searched, ["src/ok.ts"]);
    assert_eq!(value.matches.len(), 1);
    assert_eq!(coverage.population(), 2);
    assert!(matches!(
        coverage.gaps(),
        [Gap::UnreadableFile { file, reason }]
            if file.as_str() == "src/bad.ts"
                && reason == "the file is not a regular file, so it is not read"
    ));
}

fn matched_lines(value: &code_contract::MatchAnswer) -> Vec<u32> {
    value
        .matches
        .iter()
        .map(|found| found.span.start().line.get())
        .collect()
}

#[test]
fn a_match_inside_the_arguments_of_a_macro_is_found_and_the_answer_stays_complete() {
    let root = workspace(&[(
        "src/a.rs",
        "fn f(items: Vec<u8>) {\n    assert!(items.is_empty());\n    println!(\"{}\", format!(\"{}\", items.is_empty()));\n    let v = vec![items.is_empty(); 2];\n}\n",
    )]);
    let value = answered(ask(
        &root,
        pattern(LanguageName::Rust, "$X.is_empty()", &[]),
        None,
    ));

    assert_eq!(matched_lines(&value), [2, 3, 4]);
    let columns: Vec<u32> = value
        .matches
        .iter()
        .map(|found| found.span.start().column.get())
        .collect();
    assert_eq!(columns, [13, 34, 18]);
    assert_eq!(value.matches[0].captures[0].text, "items");
}

#[test]
fn a_match_inside_a_markup_macro_body_is_found_where_the_body_reads_as_rust() {
    let root = workspace(&[(
        "src/view.rs",
        "fn view(state: State) -> Element {\n    rsx! {\n        div { class: \"p-0\", if state.links.is_empty() && !query().is_empty() {\n            span { \"none\" }\n        } else { List { links: state.links } } }\n    }\n}\n",
    )]);
    let value = answered(ask(
        &root,
        pattern(LanguageName::Rust, "$X.is_empty()", &[]),
        None,
    ));

    assert_eq!(matched_lines(&value), [3, 3]);
    let receivers: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.captures[0].text.as_str())
        .collect();
    assert_eq!(receivers, ["state.links", "query()"]);
}

#[test]
fn a_macro_body_that_does_not_read_as_rust_and_holds_the_word_of_the_pattern_is_a_gap() {
    let root = workspace(&[(
        "src/a.rs",
        "fn f() {\n    quote! { #items . is_empty ?? };\n    log!(\"is_empty\");\n}\n",
    )]);
    let outcome = ask(
        &root,
        pattern(LanguageName::Rust, "$X.is_empty()", &[]),
        None,
    );
    let Outcome::Incomplete { value, coverage } = outcome else {
        panic!("expected an incomplete answer, found {outcome:?}");
    };

    assert_eq!(value.matches, []);
    let places: Vec<u32> = coverage
        .gaps()
        .iter()
        .flat_map(|gap| match gap {
            Gap::NoVerdict { at, .. } => at.iter().map(|at| at.line.get()).collect::<Vec<u32>>(),
            other => panic!("expected a gap with no verdict, found {other:?}"),
        })
        .collect();
    assert_eq!(places, [2]);
}

#[test]
fn a_match_inside_a_repetition_of_a_macro_rules_body_is_found() {
    let root = workspace(&[(
        "src/a.rs",
        "macro_rules! join {\n    ($($item:expr),+) => {{\n        let mut result = String::new();\n        $(\n            let class = $item;\n            if !class.is_empty() {\n                if !result.is_empty() {\n                    result.push(' ');\n                }\n            }\n        )*\n        result\n    }};\n}\n",
    )]);
    let outcome = ask(
        &root,
        pattern(LanguageName::Rust, "$X.is_empty()", &[]),
        None,
    );
    let (Outcome::Answered { value, .. } | Outcome::Incomplete { value, .. }) = outcome else {
        panic!("expected matches, found {outcome:?}");
    };

    assert_eq!(matched_lines(&value), [6, 7]);
}

#[test]
fn a_match_in_a_markup_body_that_reaches_past_the_window_of_tokens_is_a_gap_and_never_cut_short() {
    let receiver = (0..14)
        .map(|step| format!("s{step}"))
        .collect::<Vec<_>>()
        .join(".");
    let root = workspace(&[(
        "src/view.rs",
        &format!(
            "fn view() -> Element {{\n    rsx! {{\n        div {{ class: \"p-0\", if {receiver}.is_empty() {{ span {{ \"none\" }} }} }}\n    }}\n}}\n"
        ),
    )]);
    let outcome = ask(
        &root,
        pattern(LanguageName::Rust, "$X.is_empty()", &[]),
        None,
    );
    let Outcome::Incomplete { value, .. } = outcome else {
        panic!("expected an incomplete answer, found {outcome:?}");
    };

    assert_eq!(value.matches, []);
}
