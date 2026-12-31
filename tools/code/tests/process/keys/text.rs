//! Text and JSON agreement, the opening of an answer and the characters of a column.

use super::*;

/// The places of one list of the text, as `file:line:column`, under the heading of the list. A
/// file is indented by two spaces; an entry, and the holder that groups entries, by more.
fn places_under(text: &str, heading: &str) -> BTreeSet<String> {
    let mut places = BTreeSet::new();
    let mut file = "";
    let mut under = false;
    for line in text.lines() {
        // A line that is not indented is a heading.
        if !line.starts_with("  ") {
            under = line.starts_with(heading);
            continue;
        }
        let entry = line.trim_start();
        match (under, line.starts_with("    ")) {
            // A holder line names no place: `in greet, lines 2–4`.
            (true, true) if entry.starts_with(|first: char| first.is_ascii_digit()) => {
                let at = entry.split("  ").next().expect("the place of an entry");
                places.insert(format!("{file}:{at}"));
            }
            (true, false) => file = entry,
            _ => {}
        }
    }
    places
}

/// The answer opens with the symbol as `show` gives it (rule R4), in the JSON and in the text.
/// By hand, from `named.ts`: the function is exported, its name starts at 2:17, and its body
/// ends on line 4.
#[test]
fn refs_opens_with_the_symbol_as_show_gives_it() {
    let root = make_fixture("typescript");
    let target = "packages/core/src/named.ts#greet";
    let answer = outcome(root.path(), "refs", target, &[], 0);
    let shown = list(&answer["value"]["shown"]);
    assert_eq!(shown.len(), 1);
    assert_eq!(
        (&shown[0]["kind"], &shown[0]["exported"], &shown[0]["lines"]),
        (
            &json!("function"),
            &json!(true),
            &json!({"first": 2, "last": 4})
        )
    );
    let in_text = code(root.path(), &["refs", target]);
    let second = stdout(&in_text).lines().nth(1).map(str::to_owned);
    assert_eq!(
        second.as_deref(),
        Some(
            format!(
                "symbol: packages/core/src/named.ts:2:17  exported function · lines 2–4 · {}",
                shown[0]["signature"].as_str().expect("a head")
            )
            .as_str()
        )
    );
}

#[test]
fn the_text_and_the_json_of_one_question_show_one_result() {
    let root = make_fixture("typescript");
    let target = "packages/core/src/named.ts#greet";
    let answer = outcome(root.path(), "refs", target, &[], 0);
    let value = &answer["value"];
    let in_text = code(root.path(), &["refs", target]);
    assert_eq!(in_text.status.code(), Some(0));
    let in_text = stdout(&in_text);
    let (found, other) = (
        list(&value["references"]).len(),
        list(&value["others"]).len(),
    );
    assert!(found > 1 && other > 1, "the question has several of each");
    // The symbol line has its own test, `refs_opens_with_the_symbol_as_show_gives_it`.
    let mut lines = in_text.lines().filter(|line| !line.starts_with("symbol: "));
    assert_eq!(
        lines.next(),
        Some(
            format!(
                "answered: {found} references · {other} other occurrences · {} occurrences, all examined",
                answer["coverage"]["population"]
            )
            .as_str()
        )
    );
    let canonical = std::fs::canonicalize(root.path()).expect("the folder of the fixture");
    assert_eq!(
        lines.next(),
        Some(format!("scope: workspace {} · symbol {target}", canonical.display()).as_str())
    );
    // Each list of the JSON is one list of the text, with the same places and no other.
    let starts = |entries: &Value| -> BTreeSet<String> {
        list(entries)
            .iter()
            .map(|entry| place(&entry["span"]))
            .collect()
    };
    assert_eq!(
        places_under(&in_text, "references in "),
        starts(&value["references"])
    );
    assert_eq!(
        places_under(&in_text, "other occurrences:"),
        starts(&value["others"])
    );
    assert!(
        in_text.contains(&format!(
            "provider: tsrs {}\nnext: ",
            text(&value["provider"]["version"])
        )),
        "{in_text}"
    );
}

#[test]
fn a_column_counts_characters_after_a_character_that_is_two_utf16_units() {
    let root = make_fixture("typescript");
    let line = "const mark = \"😀\"; greet(\"unicode\"); greet(\"again\");";
    std::fs::write(
        root.path().join("packages/app/src/unicode.ts"),
        format!("import {{ greet }} from '@fix/core';\n{line}\n"),
    )
    .expect("a source file");
    let answer = outcome(
        root.path(),
        "refs",
        "packages/core/src/named.ts#greet",
        &[],
        0,
    );
    // Eighteen characters stand before the first call, and one of them is two UTF-16 units.
    // So the server says unit 19 from 0, and the answer says column 19 from 1. A column that
    // was the unit of the server plus one would be 20.
    let on_the_line: Vec<(u64, &str)> = list(&answer["value"]["references"])
        .iter()
        .filter(|reference| {
            reference["span"]["file"] == "packages/app/src/unicode.ts" && reference["span"]["start"]["line"] == 2
        })
        .map(|reference| {
            (
                reference["span"]["start"]["column"]
                    .as_u64()
                    .expect("a column"),
                text(&reference["lineText"]),
            )
        })
        .collect();
    assert_eq!(on_the_line, [(19, line), (37, line)]);
}
