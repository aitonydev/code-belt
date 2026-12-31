//! The kind, the export and the head of each declaration that `show` gives.

use code_contract::ShowAnswer;

use super::{request, text_of};
use crate::show_text;

/// Counted by hand in `counter.ts`: the class starts on line 1 and its body ends on line 19; it
/// is exported, and the getter of line 12 and the setter of line 16 are one symbol, `value`.
#[test]
fn show_gives_the_kind_the_export_and_the_head_of_each_declaration() {
    let file = "packages/core/src/counter.ts";
    let Ok(ShowAnswer::Symbol { symbol }) = show_text(&request(file, Some("Counter.value"), None), text_of(file)) else {
        panic!("Counter.value is a symbol");
    };
    let seen: Vec<(u32, &str, bool, &str)> = symbol
        .declarations
        .iter()
        .map(|it| {
            let declaration = &it.declaration;
            let kind = match declaration.kind {
                code_contract::SymbolKind::Getter => "getter",
                code_contract::SymbolKind::Setter => "setter",
                _ => "other",
            };
            (
                declaration.lines.first.get(),
                kind,
                declaration.exported,
                declaration.signature.as_str(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (12, "getter", true, "get value(): number"),
            (16, "setter", true, "set value(next: number)"),
        ]
    );
    let Ok(ShowAnswer::Symbol { symbol }) = show_text(&request(file, Some("Counter"), None), text_of(file)) else {
        panic!("Counter is a symbol");
    };
    let class = &symbol.declarations[0];
    assert_eq!(class.declaration.signature.as_str(), "export class Counter");
    assert!(class.source.starts_with("export class Counter {"));
    assert!(class.source.ends_with('}'));
}
