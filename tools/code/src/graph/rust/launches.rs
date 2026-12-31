//! The programs that a Rust test starts by name. Cargo builds the binaries of a package for its
//! integration tests and names each in `CARGO_BIN_EXE_<name>`; the crate `assert_cmd` takes the
//! name itself. The test then depends on every file of that program, with no import between them.

use std::ops::Range;

/// What stands before the name of a binary in a test, up to the name.
const BEFORE: [&str; 4] = [
    "\"CARGO_BIN_EXE_",
    "cargo_bin(\"",
    "cargo_bin!(\"",
    "cargo_bin_cmd!(\"",
];

/// Each binary that the text names as one to start, with the place of its name.
pub(super) fn launched(text: &str) -> Vec<(String, Range<usize>)> {
    let named = |before: &'static str| {
        text.match_indices(before).filter_map(move |(at, _)| {
            let start = at + before.len();
            let end = start + text[start..].find('"')?;
            let name = &text[start..end];
            let is_a_name = |letter: char| letter.is_alphanumeric() || matches!(letter, '-' | '_');
            (!name.is_empty() && name.chars().all(is_a_name)).then(|| (name.to_owned(), start..end))
        })
    };
    BEFORE.into_iter().flat_map(named).collect()
}

#[cfg(test)]
mod tests {
    use super::launched;

    #[test]
    fn a_program_is_named_by_cargo_or_by_assert_cmd() {
        let names = |text| {
            launched(text)
                .iter()
                .map(|(name, _)| name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("env!(\"CARGO_BIN_EXE_my-tool\")"), ["my-tool"]);
        assert_eq!(
            names("Command::cargo_bin(\"tool\").unwrap(); cargo_bin_cmd!(\"other\")"),
            ["tool", "other"]
        );
        for open in [
            "// set CARGO_BIN_EXE_tool",
            "format!(\"CARGO_BIN_EXE_{name}\")",
            "cargo_bin(name)",
        ] {
            assert!(names(open).is_empty(), "{open}");
        }
    }
}
