//! What `show` reads from the index of a workspace for a file. A declaration is pending until its
//! meaning is recorded, fresh while its file keeps the digest it rests on, and stale once that file
//! changes. A budget cuts a file answer, and its continuation resumes after the cut.

#[path = "show/fixture.rs"]
mod fixture;
#[path = "show/folders.rs"]
mod folders;

use ait_core::Outcome;
use code_contract::{Freshness, Gap, Refusal, ShowAnswer, WorkspacePath};

use crate::index::{Basis, Writer, database_for, meaning_row};
use fixture::{answered, budgeted, canonical, code, delete, file_meaning, record, request, workspace, write};

#[test]
fn a_declaration_without_a_recorded_meaning_is_pending_and_names_no_gap() {
    let folder = workspace(&[("a.ts", "export function f() {}\nexport const g = 1;\n")]);
    let home = tempfile::tempdir().expect("a home");
    let answer = answered(code(&canonical(&folder), home.path()).show(&request("a.ts")));
    let meaning = file_meaning(&answer);
    assert_eq!(meaning.len(), 2, "{answer:?}");
    for declaration in meaning {
        assert_eq!(
            declaration.meaning.freshness,
            Freshness::Pending {},
            "{answer:?}"
        );
        assert!(declaration.meaning.origin.is_none(), "{answer:?}");
    }
}

#[test]
fn a_recorded_meaning_is_fresh_until_the_file_it_rests_on_changes() {
    let text = "export function f() {}\n";
    let folder = workspace(&[("a.ts", text)]);
    let root = canonical(&folder);
    let home = tempfile::tempdir().expect("a home");
    answered(code(&root, home.path()).show(&request("a.ts")));
    record(home.path(), &root, "a.ts", "f", text);

    let fresh = answered(code(&root, home.path()).show(&request("a.ts")));
    assert!(
        matches!(
            file_meaning(&fresh)[0].meaning.freshness,
            Freshness::Fresh { .. }
        ),
        "{fresh:?}"
    );

    // The same name with other text: the declaration is still there, and its digest is not.
    write(&root, "a.ts", "export function f() { return 1; }\n");

    let stale = answered(code(&root, home.path()).show(&request("a.ts")));
    let Freshness::Stale { changed, .. } = &file_meaning(&stale)[0].meaning.freshness else {
        panic!("a stale fact was expected: {stale:?}");
    };
    assert_eq!(
        changed,
        &vec![WorkspacePath::parse("a.ts").expect("a path")],
        "{stale:?}"
    );
}

#[test]
fn changing_package_module_mode_marks_saved_meaning_stale() {
    let source = "export const f = 1;";
    let manifest = r#"{"type":"module"}"#;
    let folder = workspace(&[("a.ts", source), ("package.json", manifest)]);
    let root = canonical(&folder);
    let home = tempfile::tempdir().expect("a cache root");
    let basis = [("a.ts", source), ("package.json", manifest)]
        .into_iter()
        .map(|(path, text)| Basis {
            file: WorkspacePath::parse(path).expect("an input path"),
            digest: blake3::hash(text.as_bytes()).to_hex().to_string(),
        })
        .collect();
    let row = meaning_row("a.ts", "f", basis);
    let database = database_for(home.path(), &root);
    let mut writer = Writer::open(&database, root.to_str().expect("a UTF-8 root")).expect("a writer");
    writer.record_meaning(&row).expect("a saved fact");
    drop(writer);
    let session = code(&root, home.path());
    let fresh = answered(session.show(&request("a.ts")));
    assert_eq!(
        file_meaning(&fresh)[0].meaning.freshness,
        Freshness::Fresh { snapshot: row.snapshot.clone() }
    );

    write(&root, "package.json", r#"{"type":"commonjs"}"#);
    let stale = answered(session.show(&request("a.ts")));
    assert_eq!(
        file_meaning(&stale)[0].meaning.freshness,
        Freshness::Stale {
            snapshot: row.snapshot,
            changed: vec![WorkspacePath::parse("package.json").expect("the package input")],
        }
    );
}

#[test]
fn a_budget_cuts_a_file_answer_and_its_continuation_resumes_after_the_cut() {
    let pages = paged_names("export function alpha() {}\nexport function beta() {}\nexport function gamma() {}\n");
    assert_eq!(pages, [vec!["alpha"], vec!["beta"], vec!["gamma"]]);
}

#[test]
fn a_continuation_never_skips_the_second_declaration_on_a_line() {
    let pages = paged_names("export const alpha = 1; export const beta = 2;\nexport const gamma = 3;\n");
    assert_eq!(pages, [vec!["alpha", "beta"], vec!["gamma"]]);
}

#[test]
fn a_large_outline_returns_all_declarations_until_a_caller_requests_paging() {
    let mut source = String::new();
    for number in 0..200 {
        use std::fmt::Write as _;
        writeln!(
            source,
            "export function item_{number:03}_with_a_deliberately_long_identifier(): number {{ return {number}; }}"
        )
        .expect("write a declaration");
    }
    let folder = workspace(&[("a.ts", &source)]);
    let home = tempfile::tempdir().expect("a home");
    let session = code(&canonical(&folder), home.path());
    let ShowAnswer::File { meaning, next, .. } = answered(session.show(&request("a.ts"))) else {
        panic!("a file outline was expected");
    };
    assert_eq!(meaning.len(), 200);
    assert!(next.is_none());
    assert!(matches!(
        answered(session.show(&budgeted("a.ts"))),
        ShowAnswer::File { next: Some(_), .. }
    ));
}

#[test]
fn a_saved_page_refuses_changed_source_but_a_bare_cursor_seeks_live() {
    let text = "export const alpha = 1;
export const beta = 2;
";
    let folder = workspace(&[("a.ts", text)]);
    let root = canonical(&folder);
    let home = tempfile::tempdir().expect("a home");
    let ShowAnswer::File { next: Some(next), .. } = answered(code(&root, home.path()).show(&budgeted("a.ts"))) else {
        panic!("the small budget must return a cursor");
    };
    let mut resume = next.request;
    assert!(resume.continuation.is_some());
    let restarted = code(&root, home.path());
    let before = answered(restarted.show(&resume));
    assert_eq!(file_meaning(&before)[0].name.to_string(), "beta");

    write(
        &root,
        "a.ts",
        "export const alpha = 1;
export const gamma = 3;
",
    );
    assert!(matches!(
        restarted.show(&resume),
        Outcome::Refused { refusal: Refusal::StaleContinuation {} }
    ));
    let saved = resume.clone();
    resume.continuation = None;
    let live = answered(restarted.show(&resume));
    assert_eq!(file_meaning(&live)[0].name.to_string(), "gamma");

    delete(&root, "a.ts");
    assert!(matches!(
        restarted.show(&saved),
        Outcome::Refused { refusal: Refusal::StaleContinuation {} }
    ));
}

#[test]
fn an_unqualified_snapshot_reports_the_omitted_page_without_a_bare_cursor() {
    let folder = workspace(&[("a.ts", "export const alpha = 1;\nexport const beta = 2;\n")]);
    let root = canonical(&folder);
    let home = tempfile::tempdir().expect("a home");
    std::fs::File::create(root.join("oversized.ts"))
        .expect("a workspace input")
        .set_len(256 * 1024 * 1024 + 1)
        .expect("an input over the snapshot bound");
    let Outcome::Incomplete { value: ShowAnswer::File { meaning, next, .. }, coverage } =
        code(&root, home.path()).show(&budgeted("a.ts"))
    else {
        panic!("an unqualified page must be incomplete");
    };
    assert_eq!(meaning[0].name.to_string(), "alpha");
    assert!(next.is_none());
    assert!(coverage.gaps().iter().any(|gap| matches!(
        gap,
        Gap::EvidenceSourceUnavailable { program, .. }
        if program.contains("the rest of the page has no verifiable continuation")
    )));
}

fn paged_names(source: &str) -> Vec<Vec<String>> {
    let folder = workspace(&[("a.ts", source)]);
    let home = tempfile::tempdir().expect("a home");
    let session = code(&canonical(&folder), home.path());
    let mut next = Some(budgeted("a.ts"));
    let mut pages = Vec::new();
    while let Some(page) = next.take() {
        assert!(pages.len() < 3, "a continuation must progress: {pages:?}");
        let ShowAnswer::File { meaning, next: rest, .. } = answered(session.show(&page)) else {
            panic!("a file answer was expected");
        };
        pages.push(meaning.iter().map(|entry| entry.name.to_string()).collect());
        next = rest.map(|rest| rest.request);
    }
    pages
}
