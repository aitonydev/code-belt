use code_contract::WorkspacePath;

use super::{Places, position};

#[test]
fn a_position_counts_lines_from_one_and_characters_from_one() {
    let text = "ab\ncd";
    let at = position(text, 4);
    assert_eq!((at.line.get(), at.column.get()), (2, 2));
}

#[test]
fn a_column_counts_characters_and_not_bytes() {
    let text = "é\nx";
    let at = position(text, text.find('x').expect("the fixture holds x"));
    assert_eq!((at.line.get(), at.column.get()), (2, 1));
    let after_e_acute = position(text, "é".len());
    assert_eq!(
        (after_e_acute.line.get(), after_e_acute.column.get()),
        (1, 2)
    );
}

#[test]
fn a_span_ends_at_the_first_place_after_its_last_character() {
    let file = WorkspacePath::parse("a.rs").expect("a path");
    let text = "Some(1)\n";
    let places = Places::of(&file, text);
    let found = places.span(&(0..7)).expect("a span of seven bytes");
    assert_eq!(found.end().column.get(), 8);
    assert!(places.span(&(3..3)).is_none());
}

#[test]
fn a_line_text_is_cut_to_the_part_of_its_line_that_the_range_covers() {
    let text = "fn f() {\n  Some(1);\n}\n";
    let start = text.find("Some").expect("the fixture holds Some");
    let file = WorkspacePath::parse("a.rs").expect("a path");
    let line = Places::of(&file, text)
        .line_of(&(start..start + 7))
        .expect("a line of the match");
    assert_eq!(line.as_str(), "  Some(1);");
}

#[test]
fn the_places_of_a_file_are_the_positions_of_its_offsets() {
    let file = WorkspacePath::parse("a.rs").expect("a path");
    for text in ["", "\n", "é\r\nxy\n\nz", "ab\ncd\n"] {
        let places = Places::of(&file, text);
        for (offset, _) in text.char_indices().chain([(text.len(), ' ')]) {
            assert_eq!(
                places.position(offset),
                position(text, offset),
                "{offset} of {text:?}"
            );
        }
    }
}
