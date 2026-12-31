//! The key-wide tests of the construct fixture: the counts, the deletion questions and the callers.

use super::*;
use crate::implementations::assert_implementations;

#[test]
fn the_construct_key_holds_for_every_symbol() {
    assert_pinned_tsrs();
    let root = make_fixture("typescript");
    let key = FixtureKey::read("typescript");
    let mut caller_cases = BTreeSet::from(["T01", "T15", "T20", "T22"]);
    let (mut symbols, mut reference_places, mut declarations, mut related) = (0, 0, 0, 0);
    for symbol in list(&key.key["symbols"]) {
        let target = key.target(symbol);
        let answer = outcome(root.path(), "refs", &target, &[], 0);
        assert_eq!(answer["kind"], "answered", "{target}");
        let value = &answer["value"];

        let expected = FixtureKey::expected(symbol);
        assert_as_keyed(&target, &expected, &FixtureKey::observed(symbol, &answer));
        let implementations: Vec<_> = list(&symbol["implementations"])
            .iter()
            .map(|site| text(site).split('=').next().unwrap())
            .collect();
        assert_implementations(&target, &answer, &implementations);
        if caller_cases.remove(text(&symbol["id"])) {
            assert_eq!(target, key_target(symbol));
            let calls: Vec<_> = list(&value["references"])
                .iter()
                .filter(|reference| reference["usage"] == "call")
                .collect();
            assert_calls(&key.key, symbol, &calls);
        }
        assert_eq!(
            answer["coverage"]["population"],
            list(&value["references"]).len() + list(&value["others"]).len(),
            "{target}: population"
        );
        symbols += 1;
        reference_places += list(&expected["references"]).len();
        declarations += list(&symbol["declarations"]).len();
        related += list(&expected["relatedDeclarations"]).len();
    }
    assert!(
        caller_cases.is_empty(),
        "missing caller cases: {caller_cases:?}"
    );
    assert_eq!(
        (symbols, reference_places, declarations, related),
        (30, 102, 35, 3)
    );
}

#[test]
fn the_deletion_questions_of_the_key_have_their_true_answers() {
    let root = make_fixture("typescript");
    let key = read_json("typescript", "key.json");
    let (mut yes, mut no) = (0, 0);
    for case in list(&key["safeDelete"]["cases"]) {
        if the_deletion_case_has_its_true_answer(root.path(), case) {
            yes += 1;
        } else {
            no += 1;
        }
    }
    assert_eq!((yes, no), (2, 11));
}

/// Asks one case of the key as `can-delete`, in JSON and in text, and checks both against the
/// true answer of the key. Returns whether the key says that the symbol is safe to delete.
fn the_deletion_case_has_its_true_answer(root: &Path, case: &Value) -> bool {
    let target = text(&case["ask"]);
    let safe = case["safe"].as_bool().expect("the true answer");
    let answer = outcome(root, "can-delete", target, &[], i32::from(!safe));
    assert_eq!(answer["kind"], "answered", "{target}");
    let in_text = code(root, &["can-delete", target]);
    assert_eq!(in_text.status.code(), Some(i32::from(!safe)), "{target}");
    let first = stdout(&in_text).lines().next().map(str::to_owned);
    let found = list(&answer["value"]["references"]).len();
    let name = target.rsplit('#').next().expect("the name of the target");
    if safe {
        assert_eq!(found, 0, "{target}");
        assert_eq!(
            first,
            Some(format!("yes: no reference to {name} in this workspace"))
        );
    } else {
        assert!(found > 0, "{target}: {}", text(&case["why"]));
        assert_eq!(first, Some(format!("no: {}", references_to(found, name))));
    }
    safe
}

/// The words `1 reference to name` or `2 references to name`.
fn references_to(found: usize, name: &str) -> String {
    let noun = if found == 1 {
        "reference"
    } else {
        "references"
    };
    format!("{found} {noun} to {name}")
}

/// The callers of four symbols of the construct key (`callers` and `callSites` of `key.json`):
/// the references whose usage is `call` are exactly the call sites of the key, and grouped by
/// their holder they are the key's callers with their number of calls. A holder that is no
/// function, or no holder, is the top level of the file: the key writes `<module>`.
pub(super) fn assert_calls(key: &Value, symbol: &Value, calls: &[&Value]) {
    let id = text(&symbol["id"]);
    let sites: BTreeSet<String> = calls.iter().map(|call| place(&call["span"])).collect();
    let keyed: BTreeSet<String> = list(&symbol["callSites"])
        .iter()
        .map(|site| text(site).to_owned())
        .collect();
    assert_eq!(sites, keyed, "{id}: the call sites");
    let callers = callers_of(calls);
    let wanted: BTreeMap<(String, String), u64> = list(&key["callers"][id])
        .iter()
        .map(|row| {
            let calls = row["calls"].as_u64().expect("a number");
            (
                (
                    text(&row["file"]).to_owned(),
                    text(&row["caller"]).to_owned(),
                ),
                calls,
            )
        })
        .collect();
    assert_eq!(callers, wanted, "{id}: the callers");
}

/// The calls counted by file and by caller, as the key counts them: the caller is the innermost
/// function, method or accessor that holds the call, or `<module>`.
fn callers_of(calls: &[&Value]) -> BTreeMap<(String, String), u64> {
    let mut callers = BTreeMap::new();
    for call in calls {
        let holder = &call["holder"];
        let function = ["function", "method", "getter", "setter"]
            .iter()
            .any(|kind| holder["kind"] == *kind);
        let caller = if function {
            text(list(&holder["name"]).last().expect("a name")).to_owned()
        } else {
            "<module>".to_owned()
        };
        *callers
            .entry((text(&call["span"]["file"]).to_owned(), caller))
            .or_default() += 1;
    }
    callers
}
