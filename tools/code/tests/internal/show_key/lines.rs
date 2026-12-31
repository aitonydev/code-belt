//! The lines that `show` gives for each symbol of the key's section `read`.

use code_contract::ShowAnswer;

use super::{key, request, text_of};
use crate::show_text;

/// `read`: the first line of the first declaration and the last line of the last, for each
/// symbol of the key. The key states these lines inclusive and 1-based, as `Lines` does.
#[test]
fn show_gives_the_lines_of_each_symbol_that_the_key_reads() {
    let key = key();
    let cases = key["read"].as_object().expect("the section read");
    let mut checked = 0;
    for (asked, expected) in cases.iter().filter(|(asked, _)| *asked != "about") {
        let (file, name) = asked.split_once('#').expect("path#Name");
        let answer = show_text(&request(file, Some(name), None), text_of(file));
        let Ok(ShowAnswer::Symbol { symbol }) = answer else {
            panic!("{asked}: no symbol: {answer:?}");
        };
        let first = symbol
            .declarations
            .iter()
            .map(|it| it.declaration.lines.first.get())
            .min();
        let last = symbol
            .declarations
            .iter()
            .map(|it| it.declaration.lines.last.get())
            .max();
        let wanted = |field: &str| expected[field].as_u64().and_then(|n| u32::try_from(n).ok());
        assert_eq!((first, last), (wanted("start"), wanted("end")), "{asked}");
        // The source of each declaration is its lines and nothing else.
        for sourced in &symbol.declarations {
            let lines = sourced.declaration.lines;
            assert_eq!(
                u32::try_from(sourced.source.lines().count()).expect("a small count"),
                lines.last.get() - lines.first.get() + 1,
                "{asked}"
            );
        }
        checked += 1;
    }
    assert_eq!(checked, 4, "the section read holds four symbols");
}
