//! Positions and edits for the tests of the change, built through the constructors of the contract.

use std::num::NonZeroU32;

use code_contract::{Edit, Position, Span, WorkspacePath};

/// The position of a line and a column, both counted from 1.
pub(super) fn at(line: u32, column: u32) -> Position {
    Position { line: NonZeroU32::new(line).expect("a line from 1"), column: NonZeroU32::new(column).expect("a column from 1") }
}

/// The edit that replaces the text of `file` from one position to another with `new_text`.
pub(super) fn edit(file: &str, from: (u32, u32), to: (u32, u32), new_text: &str) -> Edit {
    let file = WorkspacePath::parse(file).expect("a workspace path");
    Edit {
        span: Span::new(file, at(from.0, from.1), at(to.0, to.1))
            .expect("a span")
            .into(),
        new_text: new_text.to_owned(),
    }
}
