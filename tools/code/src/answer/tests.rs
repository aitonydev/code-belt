//! The tests of `answer`: the helpers every test shares, and one child for each kind of verdict.

mod places;
mod unused;
mod verdicts;

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use ait_core::Outcome;
use code_contract::{Gap, LineText, Position, Provider, RefsSymbolOutcome, Span, SymbolName, Verdict, WorkspacePath};

use crate::answer::{Definition, Examined, Said, Target, refs};
use crate::workspace::Occurrence;

fn file(path: &str) -> WorkspacePath {
    WorkspacePath::parse(path).expect("a path inside the workspace")
}

fn number(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).expect("a number from 1")
}

fn position(line: u32, column: u32) -> Position {
    Position { line: number(line), column: number(column) }
}

/// An occurrence of a word of five characters, on a line of plain letters: its byte in the
/// file is `line * 100 + column`, so two places never share a byte.
fn occurrence(line: u32, column: u32, is_code: bool) -> Occurrence {
    let start_byte = usize::try_from(line * 100 + column).unwrap();
    Occurrence {
        start_byte,
        end_byte: start_byte + 5,
        position: position(line, column),
        end_column: number(column + 5),
        utf16_column: column - 1,
        line_text: LineText::new(format!("line {line}")).expect("a line of text"),
        is_code,
        declares: false,
    }
}

fn examined(line: u32, column: u32, said: Said) -> Examined {
    Examined { occurrence: occurrence(line, column, true), alias: None, said }
}

/// The provider defines a place at this line and column of a file, both from 1.
fn defined(path: &str, line: u32, column: u32) -> Said {
    Said::Defined(vec![Definition {
        file: Some(file(path)),
        place: (line - 1, column - 1),
        span: Span::new(
            file(path),
            position(line, column),
            position(line, column + 5),
        )
        .ok(),
    }])
}

/// The outcome for a target that `src/store.ts` declares at 1:17 and at 2:17.
fn outcome(examined: Vec<(&str, Vec<Examined>)>, not_examined: Vec<Gap>) -> RefsSymbolOutcome {
    let target_file = file("src/store.ts");
    let name = SymbolName::new(vec!["build".to_owned()]).expect("a name");
    let declarations = [occurrence(1, 17, true), occurrence(2, 17, true)];
    refs(
        Target { file: &target_file, name: &name, declarations: &declarations, shown: &[] },
        examined
            .into_iter()
            .map(|(path, occurrences)| (file(path), occurrences))
            .collect::<BTreeMap<_, _>>(),
        &BTreeMap::new(),
        not_examined,
        "snapshot".to_owned(),
        Provider { name: "tsrs".to_owned(), version: "test".to_owned() },
        Vec::new(),
    )
    .expect("every place of the record is a span")
}
