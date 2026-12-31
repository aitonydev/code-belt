use std::path::Path;

use ait_core::Missing;

use super::*;

#[test]
fn an_incomplete_answer_prints_each_list_apart_and_each_gap_as_a_sentence() {
    let request = request("src/store.ts#makeStore", None);
    let asked = Asked { workspace: Path::new("/work/app"), request: &request };
    let expected = format!(
        "\
incomplete: 3 references · 3 other occurrences · 2 evidence gaps · 8 occurrences in the population
scope: workspace /work/app · symbol src/store.ts#makeStore
references in product files: 3 in 1 file
  src/main.ts
    1:10  import under another name  import {{ makeStore as build }} from './store';
    1:23  alias binding: build  import {{ makeStore as build }} from './store';
    4:15  call through build  const store = build();
no reference in test, generated, tooling files
other occurrences:
  src/main.ts
    7:5  [another symbol, declared at src/main.ts:7:5]  makeStore: 1,
  src/store.ts
    1:4  [not code]  // makeStore builds the store.
    3:17  [declaration]  export function makeStore(): Store {{
evidence gaps:
  the folder src/locked could not be read: Permission denied (os error 13)
  src/user.ts has no verdict at 4:1, 9:3: the provider gave no definition for this identifier
{END}
next: code-belt show src/store.ts#makeStore --line 3  (the full source of the selected declarations is not included in this answer)"
    );
    assert_eq!(refs(&asked, &with_gaps()), expected);
    assert_eq!(
        can_delete(&asked, &with_gaps()),
        format!("no: 3 references to makeStore; the list may be incomplete\n{expected}")
    );
    let Outcome::Incomplete { mut value, coverage } = with_gaps() else {
        panic!("the example has gaps");
    };
    value.references.clear();
    let nothing_listed: RefsSymbolOutcome = Outcome::settle(value, 5, coverage.gaps().to_vec());
    assert_eq!(
        can_delete(&asked, &nothing_listed).lines().next(),
        Some("neither: no reference to makeStore was found; it can go if no evidence gap below is a use of it")
    );
}

#[test]
fn a_complete_answer_reads_as_yes_or_no_for_deletion() {
    let request = request("src/store.ts#Store.snapshot", Some(5));
    let asked = Asked { workspace: Path::new("/work/app"), request: &request };
    let declared = (
        "Store.snapshot",
        span("src/store.ts", 5, 3..11),
        "  snapshot(): string;",
    );
    let used = Reference {
        span: span("src/main.ts", 2, 7..15),
        alias: None,
        line_text: text_of("store.snapshot();"),
        role: FileRole::Product,
        usage: Usage::Call,
        holder: None,
    };
    let implemented = OtherOccurrence {
        span: span("src/memory.ts", 9, 3..11),
        verdict: Verdict::RelatedDeclaration {},
        line_text: text_of("  snapshot(): string {"),
    };
    for (references, others, expected) in [
        (
            vec![],
            vec![],
            include_str!("../../../../tests/fixtures/complete-unused.txt"),
        ),
        (
            vec![used],
            vec![],
            include_str!("../../../../tests/fixtures/complete-used.txt"),
        ),
        (
            vec![],
            vec![implemented],
            include_str!("../../../../tests/fixtures/complete-implemented.txt"),
        ),
    ] {
        let population = u32::try_from(1 + references.len() + others.len()).unwrap();
        let outcome: RefsSymbolOutcome = Outcome::settle(
            answer(declared.clone(), references, others),
            population,
            vec![],
        );
        let expected = expected.replace(
            "{END}",
            &format!("{END}\nnext: code-belt show src/store.ts#Store.snapshot --line 5  (the full source of the selected declarations is not included in this answer)"),
        );
        assert_eq!(can_delete(&asked, &outcome), expected);
        assert_eq!(refs(&asked, &outcome), expected.split_once('\n').unwrap().1);
    }
}

#[test]
fn an_outcome_without_an_answer_is_one_sentence_in_both_readings() {
    let request = request("src/store.ts#makeStore", None);
    let asked = Asked { workspace: Path::new("/work/app"), request: &request };
    let cases: [(RefsSymbolOutcome, &str); 3] = [
        (
            Outcome::Refused { refusal: Refusal::SymbolNotFound { file: file("src/store.ts"), name: name("makeStore") } },
            "refused: src/store.ts declares no symbol makeStore",
        ),
        (
            Outcome::Unavailable {
                missing: Missing {
                    what: "the tsrs TypeScript language server".to_owned(),
                    get_it_with: "put tsrs on PATH".to_owned(),
                },
            },
            "unavailable: the tsrs TypeScript language server\nget it with: put tsrs on PATH",
        ),
        (
            Outcome::Cancelled {},
            "cancelled: the question was stopped before it ended",
        ),
    ];
    for (outcome, expected) in cases {
        assert_eq!(refs(&asked, &outcome), expected);
        assert_eq!(can_delete(&asked, &outcome), expected);
    }
}

#[test]
fn repeated_gaps_keep_all_files_and_sites_without_an_empty_location() {
    let gap = |path: &str, at: Vec<Position>, reason: &str| Gap::NoVerdict {
        file: file(path),
        at,
        reason: reason.to_owned(),
        missing_target: None,
    };
    let gaps = [
        gap(
            "src/a.rs",
            vec![position(3, 2), position(4, 2)],
            "expansion unresolved",
        ),
        gap("src/b.rs", vec![], "launch unknown"),
        gap("src/a.rs", vec![position(8, 2)], "expansion unresolved"),
        gap("src/b.rs", vec![position(9, 3)], "expansion unresolved"),
    ];
    let mut text = String::new();
    super::super::lines::gap_lines(&mut text, &gaps);
    assert_eq!(
        text,
        "evidence gaps:\n  3 gaps without a verdict — expansion unresolved\n    src/a.rs  3:2, 4:2 · 8:2\n    src/b.rs  9:3\n  src/b.rs — launch unknown\n"
    );
}

#[test]
fn a_cause_with_many_places_counts_them_for_each_file() {
    let places = |count: u32| (1..=count).map(|line| position(line, 1)).collect();
    let gap = |path: &str, at: Vec<Position>| Gap::NoVerdict {
        file: file(path),
        at,
        reason: "no definition".to_owned(),
        missing_target: None,
    };
    let gaps = [gap("src/a.rs", places(3)), gap("src/b.rs", places(40))];
    let mut text = String::new();
    super::super::lines::gap_lines(&mut text, &gaps);
    assert_eq!(
        text,
        "evidence gaps:\n  2 gaps without a verdict — no definition\n    places in each file, which --json gives: src/b.rs ×40 · src/a.rs ×3\n"
    );
}
