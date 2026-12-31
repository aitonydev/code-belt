//! The refusals of the place form of `find`: a file that no provider reads, a place with no
//! identifier of code, and a file that is not there. Each is refused by name, and never answered.

use ait_core::Outcome;
use code_contract::Refusal;

use super::{open, place, tree};

/// A file that no provider reads is refused by name.
#[test]
fn a_file_no_provider_reads_is_refused_by_name() {
    let workspace = tree(&[("notes.txt", "greet\n")]);
    let code = open(workspace.path());
    let Outcome::Refused { refusal } = place(&code, "notes.txt", 1, 1) else {
        panic!("a text file is not refused");
    };
    assert!(matches!(
        refusal,
        Refusal::NoProviderForFile { file } if file.as_str() == "notes.txt"
    ));
}

/// A place with no identifier of code is refused by name: a word in a comment, a blank line and
/// a line past the end of the file.
#[test]
fn a_place_with_no_identifier_of_code_is_refused_by_name() {
    let workspace = tree(&[("a.ts", "// greet\nconst greet = 1;\n   \n")]);
    let code = open(workspace.path());
    for (line, column) in [(1, 4), (3, 1), (9, 1)] {
        let Outcome::Refused { refusal } = place(&code, "a.ts", line, column) else {
            panic!("{line}:{column} is not refused");
        };
        assert!(matches!(
            refusal,
            Refusal::NoIdentifierAt { file, at }
                if file.as_str() == "a.ts"
                    && at.line.get() == line
                    && at.column.get() == column
        ));
    }
}

/// A file that is named but cannot be read is refused by name, not answered as empty.
#[test]
fn a_place_in_a_file_that_is_not_there_is_refused_by_name() {
    let workspace = tree(&[("a.ts", "export const x = 1;\n")]);
    let code = open(workspace.path());
    let Outcome::Refused { refusal } = place(&code, "missing.ts", 1, 1) else {
        panic!("a missing file is not refused");
    };
    assert!(matches!(
        refusal,
        Refusal::TargetFileNotRead { file, .. } if file.as_str() == "missing.ts"
    ));
}
