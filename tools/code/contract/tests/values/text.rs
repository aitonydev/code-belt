use super::support::{line, name};
use code_contract::{LineText, SymbolName};
use serde_json::json;

#[test]
fn the_name_of_a_symbol_has_at_least_one_part_and_no_part_holds_a_space_or_a_point() {
    assert_eq!(name(&["send"]).to_string(), "send");
    assert_eq!(name(&["Mailer", "send"]).to_string(), "Mailer.send");
    assert_eq!(name(&["Mailer", "#secret"]).parts(), ["Mailer", "#secret"]);
    assert_eq!(
        serde_json::to_value(name(&["Mailer", "send"])).expect("json"),
        json!(["Mailer", "send"])
    );
    for parts in [
        json!([]),
        json!([""]),
        json!(["Mailer", ""]),
        json!(["Mailer.send"]),
        json!(["Mailer send"]),
        json!(["Mailer\n"]),
    ] {
        let said = serde_json::from_value::<SymbolName>(parts.clone())
            .expect_err("the wire form keeps the rule")
            .to_string();
        assert_eq!(
            said, "the name of a symbol has at least one part, and a part is not empty and holds no space and no point",
            "{parts}"
        );
    }
}

#[test]
fn the_text_of_a_short_line_is_the_whole_line() {
    let text = "export function greet(name: string): string {";
    assert_eq!(
        LineText::around(text, 16..21).expect("a line").as_str(),
        text
    );
    // 200 characters in 400 bytes: the limit counts characters.
    let wide = "ü".repeat(200);
    assert_eq!(
        LineText::around(&wide, 0..2).expect("a line").as_str(),
        wide
    );
    assert_eq!(line(&"a".repeat(240)).as_str().chars().count(), 240);
    // Exactly the limit, in characters of two bytes: the line fits, so nothing is cut.
    let full = "ü".repeat(240);
    assert_eq!(
        LineText::around(&full, 478..480).expect("a line").as_str(),
        full
    );
    // One character more: the line is cut, and the span at its end is kept.
    let over = "ü".repeat(241);
    assert_eq!(
        LineText::around(&over, 480..482)
            .expect("a window")
            .as_str(),
        format!("…{}", "ü".repeat(238))
    );
}

#[test]
fn a_long_line_is_cut_to_a_window_around_the_span_with_a_mark_at_each_cut_end() {
    let long = format!("{}greet{}", "a".repeat(1000), "b".repeat(1000));
    let middle = LineText::around(&long, 1000..1005).expect("a window");
    assert_eq!(
        middle.as_str(),
        format!("…{}greet{}…", "a".repeat(116), "b".repeat(117))
    );
    assert_eq!(middle.as_str().chars().count(), LineText::MAX);

    // The span is at the start: nothing is cut before it, and the text after it takes the room.
    let at_start = format!("greet{}", "b".repeat(1000));
    assert_eq!(
        LineText::around(&at_start, 0..5)
            .expect("a window")
            .as_str(),
        format!("greet{}…", "b".repeat(233))
    );
    // The span is at the end: the text before it takes the room.
    let at_end = format!("{}greet", "a".repeat(1000));
    assert_eq!(
        LineText::around(&at_end, 1000..1005)
            .expect("a window")
            .as_str(),
        format!("…{}greet", "a".repeat(233))
    );
    // A span longer than the window: its start is kept.
    let name = "n".repeat(300);
    assert_eq!(
        LineText::around(&name, 0..300).expect("a window").as_str(),
        format!("{}…", "n".repeat(238))
    );
    // Characters of several bytes are never split.
    let wide = format!("{}greet{}", "ü".repeat(500), "ö".repeat(500));
    assert_eq!(
        LineText::around(&wide, 1000..1005)
            .expect("a window")
            .as_str(),
        format!("…{}greet{}…", "ü".repeat(116), "ö".repeat(117))
    );
}

#[test]
fn a_text_that_is_too_long_or_holds_a_line_ending_is_refused_by_the_constructor_and_on_the_wire() {
    assert_eq!(
        LineText::new("a".repeat(241)),
        Err("the text of a line has at most 240 characters; a longer line is cut around its span".to_owned())
    );
    assert_eq!(
        LineText::new("one\ntwo".to_owned()),
        Err("the text of a line holds no line ending".to_owned())
    );
    assert!(serde_json::from_value::<LineText>(json!("a".repeat(241))).is_err());
    assert!(serde_json::from_value::<LineText>(json!("one\r")).is_err());
    assert_eq!(
        serde_json::from_value::<LineText>(json!("let x = 1;")).expect("a line"),
        line("let x = 1;")
    );
    // A stretch that is outside the line, or that splits a character, is no span of the line.
    assert!(LineText::around("abc", 2..4).is_err());
    assert!(LineText::around("über", 1..2).is_err());
    // A stretch that ends before it starts.
    assert!(LineText::around("abc", std::ops::Range { start: 2, end: 1 }).is_err());
}
