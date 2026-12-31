use code_contract::{LineText, Position, Span, SymbolName, WorkspacePath};
use serde_json::Value;
use std::num::NonZeroU32;

pub(super) fn path(text: &str) -> WorkspacePath {
    WorkspacePath::parse(text).expect("a path inside the workspace")
}

pub(super) const fn number(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).expect("lines and columns start at 1")
}

pub(super) const fn at(line: u32, column: u32) -> Position {
    Position { line: number(line), column: number(column) }
}

/// A span on one line, `length` characters long.
pub(super) fn span(file: &str, line: u32, column: u32, length: u32) -> Span {
    Span::new(path(file), at(line, column), at(line, column + length)).expect("a span")
}

pub(super) fn line(text: &str) -> LineText {
    LineText::new(text.to_owned()).expect("the text of a line")
}

pub(super) fn name(parts: &[&str]) -> SymbolName {
    SymbolName::new(parts.iter().map(|part| (*part).to_owned()).collect()).expect("a name")
}

pub(super) fn assert_wire<T>(value: &T, wire: Value)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let written = serde_json::to_value(value).expect("write the value");
    let read: T = serde_json::from_value(wire.clone()).expect("read the fixture");
    assert_eq!((written, &read), (wire, value));
}
