use ait_core::Outcome;
use code_contract::{
    FileOutline, FileRole, FolderEntry, Freshness, Gap, Position, SchemaFinding, SchemaSeverity, Show, ShowAnswer, ShowOutcome,
    Span, WorkspacePath,
};
use std::num::NonZeroU32;

use super::{freshness_words, show};

fn empty_file(file: &WorkspacePath) -> ShowAnswer {
    ShowAnswer::File { outline: empty_outline(file), meaning: Vec::new(), validation: Vec::new(), next: None }
}

fn empty_outline(file: &WorkspacePath) -> FileOutline {
    FileOutline {
        file: file.clone(),
        declarations: Vec::new(),
        imports: Vec::new(),
        re_exports: Vec::new(),
        package_entry_points: std::collections::BTreeMap::new(),
        regions: Vec::new(),
    }
}

fn path(text: &str) -> WorkspacePath {
    WorkspacePath::parse(text).expect("a path")
}

#[test]
fn an_incomplete_show_says_incomplete_in_text_and_json_and_lists_its_gaps() {
    let file = path("src/a.ts");
    let gap = Gap::UnreadableFile { file: file.clone(), reason: "permission denied".to_owned() };
    let outcome: ShowOutcome = Outcome::settle(empty_file(&file), 1, vec![gap]);
    let text = show(&outcome);
    assert!(text.starts_with("incomplete: src/a.ts"), "{text}");
    assert!(text.contains("evidence gaps:"), "{text}");
    assert!(text.contains("permission denied"), "{text}");
    let json = serde_json::to_value(&outcome).expect("the outcome as JSON");
    assert_eq!(json["kind"], "incomplete", "{json}");
}

#[test]
fn a_complete_show_says_answered_and_names_no_gap() {
    let file = path("src/a.ts");
    let outcome: ShowOutcome = Outcome::settle(empty_file(&file), 1, Vec::new());
    let text = show(&outcome);
    assert!(text.starts_with("answered: src/a.ts"), "{text}");
    assert!(!text.contains("evidence gap"), "{text}");
}

#[test]
fn a_file_show_prints_schema_findings_and_their_source_place() {
    let file = path("config.json");
    let start = Position { line: NonZeroU32::new(2).expect("line"), column: NonZeroU32::new(3).expect("column") };
    let end = Position { line: NonZeroU32::new(2).expect("line"), column: NonZeroU32::new(8).expect("column") };
    let mut answer = empty_file(&file);
    let ShowAnswer::File { validation, .. } = &mut answer else {
        unreachable!();
    };
    validation.push(SchemaFinding {
        span: Span::new(file, start, end).expect("schema span"),
        severity: SchemaSeverity::Warning,
        message: "expected a number".to_owned(),
    });
    let text = show(&Outcome::settle(answer, 1, Vec::new()));
    assert!(text.contains("schema validation:"), "{text}");
    assert!(
        text.contains("config.json:2:3  warning  expected a number"),
        "{text}"
    );
}

#[test]
fn a_stale_fact_counts_the_files_that_changed_and_a_pending_one_says_so() {
    let changed = |names: &[&str]| Freshness::Stale {
        snapshot: "snapshot".to_owned(),
        changed: names.iter().map(|name| path(name)).collect(),
    };
    assert_eq!(freshness_words(&Freshness::Pending {}), "pending");
    assert_eq!(
        freshness_words(&Freshness::Fresh { snapshot: "s".to_owned() }),
        "fresh"
    );
    assert_eq!(
        freshness_words(&changed(&["a.ts"])),
        "stale (1 file changed)"
    );
    assert_eq!(
        freshness_words(&changed(&["a.ts", "b.ts"])),
        "stale (2 files changed)"
    );
}

#[test]
fn a_folder_lists_each_file_with_its_role_and_its_freshness() {
    let entry = FolderEntry {
        file: path("src/a.ts"),
        role: FileRole::Product,
        freshness: Freshness::Pending {},
        declarations: Vec::new(),
        meaning: Vec::new(),
        next: None,
    };
    let answer = ShowAnswer::Folder { folder: path("src"), entries: vec![entry], next: None };
    let outcome: ShowOutcome = Outcome::settle(answer, 1, Vec::new());
    let text = show(&outcome);
    assert!(text.starts_with("answered: src · 1 file\n"), "{text}");
    assert!(text.contains("src/a.ts  product · pending"), "{text}");
}

#[test]
fn a_file_answer_that_is_cut_by_the_budget_names_the_call_that_gives_the_rest() {
    let file = path("src/a.ts");
    let rest = code_contract::Next::rest(Show {
        target: code_contract::Selector::File { file: file.clone() },
        text: None,
        hierarchy: false,
        budget: None,
        after_line: NonZeroU32::new(3),
        after_file: None,
        continuation: None,
    });
    let answer =
        ShowAnswer::File { outline: empty_outline(&file), meaning: Vec::new(), validation: Vec::new(), next: Some(rest) };
    let outcome: ShowOutcome = Outcome::settle(answer, 1, Vec::new());
    let text = show(&outcome);
    // A page cursor has no spelling as options, so the whole request stays in the line.
    assert!(
        text.contains("next: code-belt show --request - --json with the request on stdin {\"afterLine\":3,"),
        "{text}"
    );
    assert!(text.contains("(the rest of the inlined lists"), "{text}");
}
