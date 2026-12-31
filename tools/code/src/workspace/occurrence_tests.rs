//! The identifier at a place: its bytes, counted in characters, and the code check that tells an
//! identifier of code from one in a comment. Each expectation is counted by hand from the text.
use std::num::NonZeroU32;

use code_contract::{Position, WorkspacePath};

use super::{code_identifier_at, identifier_bytes, occurrence_at};

fn at(line: u32, column: u32) -> Position {
    Position { line: NonZeroU32::new(line).expect("a line"), column: NonZeroU32::new(column).expect("a column") }
}

#[test]
fn a_place_in_a_word_names_the_whole_word_in_bytes() {
    // "let " is 4 bytes; "café" is 5 bytes, because é is 2 bytes and 4 characters.
    let text = "let café = 1;\n";
    assert_eq!(
        identifier_bytes(text, at(1, 5)),
        Some(4..9),
        "its first character"
    );
    assert_eq!(
        identifier_bytes(text, at(1, 8)),
        Some(4..9),
        "its last character"
    );
}

#[test]
fn a_word_of_underscores_and_dollars_is_one_identifier() {
    assert_eq!(identifier_bytes("a_b$c d", at(1, 2)), Some(0..5));
    assert_eq!(identifier_bytes("foo bar", at(1, 1)), Some(0..3));
}

#[test]
fn a_place_on_a_separator_or_past_the_line_holds_no_identifier() {
    assert_eq!(identifier_bytes("let café = 1;", at(1, 9)), None, "a space");
    assert_eq!(
        identifier_bytes("let café = 1;", at(1, 10)),
        None,
        "an operator"
    );
    assert_eq!(
        identifier_bytes("let café", at(1, 50)),
        None,
        "past the end of the line"
    );
    assert_eq!(
        identifier_bytes("let café", at(2, 1)),
        None,
        "a line the text lacks"
    );
}

#[test]
fn a_word_that_starts_with_a_digit_is_a_number_and_holds_no_identifier() {
    assert_eq!(identifier_bytes("x = 12;", at(1, 5)), None);
    assert_eq!(identifier_bytes("x = 12;", at(1, 6)), None);
}

#[test]
fn a_line_ends_at_a_carriage_return_and_line_feed() {
    assert_eq!(identifier_bytes("ab\r\ncd", at(2, 1)), Some(4..6));
}

#[test]
fn a_comment_holds_no_identifier_of_code_and_a_name_in_code_does() {
    let file = WorkspacePath::parse("src/a.ts").expect("a path");
    let text = "// greet\nconst greet = 1;\n";
    let in_comment = code_identifier_at(text, &file, at(1, 4)).expect("the text parses");
    assert!(
        in_comment.is_none(),
        "the word in the comment is no identifier of code"
    );
    let in_code = code_identifier_at(text, &file, at(2, 7))
        .expect("the text parses")
        .expect("the declared name is an identifier of code");
    // "// greet" and its line feed are 9 bytes, then "const " is 6: the name starts at byte 15.
    assert_eq!((in_code.start_byte, in_code.end_byte), (15, 20));
    assert_eq!(in_code.position, at(2, 7));
}

#[test]
fn a_static_property_can_be_selected_at_its_quote_but_plain_strings_stay_noncode() {
    let file = WorkspacePath::parse("src/a.ts").expect("a path");
    let text = "box['value']; const label = 'value';\n";
    let property = code_identifier_at(text, &file, at(1, 5))
        .expect("parsed source")
        .expect("a static property key");
    assert_eq!((property.start_byte, property.end_byte), (5, 10));
    assert!(
        code_identifier_at(text, &file, at(1, 29))
            .expect("parsed source")
            .is_none()
    );
}

#[test]
fn a_ruby_method_name_holds_its_question_or_bang_suffix_and_an_operator_does_not() {
    let file = WorkspacePath::parse("app/models/ban.rb").expect("a path");
    let text = "class Ban\n  def self.public_address?(ip)\n    ip.save! if ip!= nil\n  end\nend\n";
    let spelled = |line, column| {
        code_identifier_at(text, &file, at(line, column))
            .expect("the text parses")
            .map(|found| &text[found.start_byte..found.end_byte])
    };
    assert_eq!(spelled(2, 12), Some("public_address?"));
    assert_eq!(spelled(3, 8), Some("save!"));
    assert_eq!(spelled(3, 17), Some("ip"));
}

#[test]
fn a_name_has_a_place_inside_it_and_a_one_letter_name_only_its_start() {
    let text = "map(Entity::label, A::b)";
    let place = |start, end| occurrence_at(text, start, end).expect("one line").inside();
    assert_eq!(place(12, 17), (0, 13));
    assert_eq!(place(22, 23), (0, 22));
}
