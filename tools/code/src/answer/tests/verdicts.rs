//! Tests of the verdict of each occurrence and of `refs` on each kind of record.

use super::*;

#[test]
fn each_thing_that_the_provider_says_gives_one_verdict() {
    let mut comment = examined(9, 4, Said::Defined(Vec::new()));
    comment.occurrence.is_code = false;
    let mut through_a_local_name = examined(1, 30, Said::Listed);
    through_a_local_name.alias = Some("make".to_owned());
    // A method of another class that the provider lists: it implements the target.
    let mut implements_the_target = examined(12, 3, Said::Listed);
    implements_the_target.occurrence.declares = true;
    // The declaration of another symbol that the provider does not list.
    let mut declares_another = examined(1, 17, defined("src/user.ts", 1, 17));
    declares_another.occurrence.declares = true;
    let result = outcome(
        vec![
            (
                "src/store.ts",
                vec![
                    examined(1, 17, Said::Listed),
                    examined(2, 17, Said::Listed),
                    examined(5, 3, Said::Listed),
                ],
            ),
            (
                "src/user.ts",
                vec![
                    through_a_local_name,
                    // The same line and column as a declaration of the target, in another
                    // file.
                    declares_another,
                    examined(7, 9, defined("src/other.ts", 3, 1)),
                    comment,
                    implements_the_target,
                ],
            ),
        ],
        Vec::new(),
    );
    let Outcome::Answered { value, coverage } = result else {
        panic!("with no gap the outcome is answered");
    };
    let references: Vec<(String, Option<&str>)> = value
        .references
        .iter()
        .map(|reference| (reference.span.to_string(), reference.alias.as_deref()))
        .collect();
    let others: Vec<(String, &Verdict)> = value
        .others
        .iter()
        .map(|other| (other.span.to_string(), &other.verdict))
        .collect();
    let declarations: Vec<String> = value
        .symbol
        .declarations()
        .iter()
        .map(|declaration| declaration.span.to_string())
        .collect();
    let actual = serde_json::json!({"population": coverage.population, "deletable": value.nothing_depends_on_the_symbol(), "references": references, "others": others, "declarations": declarations});
    let expected: serde_json::Value = serde_json::from_str(include_str!("../../../tests/fixtures/verdicts.json")).unwrap();
    assert_eq!(actual, expected);
}

#[test]
fn a_place_without_a_verdict_is_in_a_gap_and_in_no_list() {
    let result = outcome(
        vec![
            (
                "src/store.ts",
                vec![
                    examined(1, 17, Said::Listed),
                    // A declaration of the target that the list does not hold.
                    examined(2, 17, defined("src/store.ts", 2, 17)),
                ],
            ),
            (
                "src/user.ts",
                vec![
                    // Not listed, and defined at a declaration of the target.
                    examined(8, 1, defined("src/store.ts", 2, 17)),
                    examined(3, 1, defined("src/store.ts", 1, 17)),
                    // Code Belt that the provider defines nowhere.
                    examined(4, 1, Said::Defined(Vec::new())),
                    examined(6, 1, Said::Failed("no answer within 20000 ms".to_owned())),
                    examined(5, 1, Said::Failed("no answer within 20000 ms".to_owned())),
                ],
            ),
        ],
        vec![Gap::UnreadableFolder { folder: file("src/locked"), reason: "permission denied".to_owned() }],
    );
    let Outcome::Incomplete { value, coverage } = result else {
        panic!("with a gap the outcome is incomplete");
    };
    assert_eq!(coverage.population(), 7);
    assert_eq!(value.references, Vec::new());
    assert_eq!(value.others.len(), 1);
    let expected: serde_json::Value = serde_json::from_str(include_str!("../../../tests/fixtures/verdict-gaps.json")).unwrap();
    assert_eq!(serde_json::to_value(coverage.gaps()).unwrap(), expected);
}

/// The rule of coverage over every mix of six occurrences, each with one of five things
/// that a provider can say: the answer is complete only when no occurrence is without a
/// verdict, and each occurrence is in exactly one list or one gap.
#[test]
fn answered_means_that_every_occurrence_has_a_verdict() {
    const OCCURRENCES: u32 = 6;
    let said = |kind: u32| match kind {
        0 => Said::Listed,
        1 => defined("src/other.ts", 3, 1),
        2 => defined("src/store.ts", 1, 17),
        3 => Said::Defined(Vec::new()),
        _ => Said::Failed("the server is gone".to_owned()),
    };
    for mix in 0..5u32.pow(OCCURRENCES) {
        let kinds: Vec<u32> = (0..OCCURRENCES)
            .map(|index| mix / 5u32.pow(index) % 5)
            .collect();
        let without_a_verdict = kinds.iter().filter(|kind| **kind >= 2).count();
        let occurrences = kinds
            .iter()
            .zip(1..)
            .map(|(kind, line)| examined(line, 1, said(*kind)))
            .collect();
        let (value, population, gaps) = match outcome(vec![("src/user.ts", occurrences)], vec![]) {
            Outcome::Answered { value, coverage } => (value, coverage.population, Vec::new()),
            Outcome::Incomplete { value, coverage } => (value, coverage.population(), coverage.gaps().to_vec()),
            _ => panic!("a record always has an answer"),
        };
        assert_eq!(gaps.is_empty(), without_a_verdict == 0, "the mix {kinds:?}");
        let in_gaps: usize = gaps.iter().map(|gap| gap.positions().len()).sum();
        assert_eq!(in_gaps, without_a_verdict, "the mix {kinds:?}");
        assert_eq!(population, OCCURRENCES, "the mix {kinds:?}");
        assert_eq!(
            value.references.len() + value.others.len() + in_gaps,
            usize::try_from(OCCURRENCES).unwrap(),
            "the mix {kinds:?}"
        );
    }
}
