//! The refusals of `show`: a name that the file does not declare, a file that does not parse and
//! an ambiguous name, and the line that makes an ambiguous name select one symbol.

use code_contract::{Refusal, ShowAnswer, SymbolName, WorkspacePath};

use super::{request, text_of};
use crate::show_text;

/// A name that the file does not declare, a file that does not parse, and an ambiguous name are
/// refused, each with its reason; none of them is an empty answer.
#[test]
fn show_refuses_what_it_cannot_answer() {
    let file = "packages/core/src/merge.ts";
    assert_eq!(
        show_text(&request(file, Some("Missing"), None), text_of(file)),
        Err(Refusal::SymbolNotFound {
            file: WorkspacePath::parse(file).expect("a path"),
            name: SymbolName::new(vec!["Missing".to_owned()]).expect("a name"),
        })
    );
    assert!(matches!(
        show_text(&request("src/broken.ts", None, None), "export function ((("),
        Err(Refusal::TargetFileNotRead { .. })
    ));
    // `tag` is a function and a namespace of one name: one symbol, so it is not ambiguous.
    let tag = show_text(&request(file, Some("tag"), None), text_of(file));
    assert!(matches!(tag, Ok(ShowAnswer::Symbol { ref symbol }) if symbol.declarations.len() == 2));
    assert!(matches!(
        show_text(&request("src/two.ts", Some("same"), None), TWO),
        Err(Refusal::TargetAmbiguous { .. })
    ));
}

/// Two symbols of one name, one on each line.
const TWO: &str = "function one() { const same = 1; }\nfunction two() { const same = 2; }\n";

/// A line selects the symbol that is declared on it, so a name that two symbols share is answered
/// with the one declaration on that line, and its source is that line.
#[test]
fn a_line_selects_the_one_symbol_of_a_shared_name_that_is_declared_on_it() {
    let answer = show_text(&request("src/two.ts", Some("same"), Some(2)), TWO);
    let Ok(ShowAnswer::Symbol { symbol }) = answer else {
        panic!("no symbol: {answer:?}");
    };
    let lines: Vec<(u32, u32)> = symbol
        .declarations
        .iter()
        .map(|it| {
            (
                it.declaration.lines.first.get(),
                it.declaration.lines.last.get(),
            )
        })
        .collect();
    assert_eq!(lines, [(2, 2)]);
    assert!(
        symbol
            .declarations
            .first()
            .is_some_and(|it| it.source.contains("same = 2")),
        "{symbol:?}"
    );
}
