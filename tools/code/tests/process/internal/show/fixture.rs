//! The workspace, the index home and the requests of the tests of `show` through `Code`. Every
//! file that a test writes or deletes lies under a temporary folder.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use ait_core::Outcome;
use code_contract::{InlinedDeclaration, Selector, Show, ShowAnswer, ShowOutcome, WorkspacePath};

use crate::index::{Basis, Writer, database_for, digest, meaning_row};
use crate::{Admission, Code, SessionPolicy};

/// A folder that holds the given files, each with its text.
pub(super) fn workspace(files: &[(&str, &str)]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a temporary folder");
    for (path, text) in files {
        write(folder.path(), path, text);
    }
    folder
}

/// Writes one file under `root`, and the folders it needs.
pub(super) fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().expect("a folder for the file")).expect("a folder");
    fs::write(full, text).expect("a source file");
}

/// Deletes one file under `root`.
pub(super) fn delete(root: &Path, path: &str) {
    fs::remove_file(root.join(path)).expect("a deletion");
}

/// The folder as `Code` admits it: an absolute path with no symbolic link.
pub(super) fn canonical(folder: &tempfile::TempDir) -> PathBuf {
    fs::canonicalize(folder.path()).expect("a canonical folder")
}

/// The workspace at `root`, with its index kept in `home`.
pub(super) fn code(root: &Path, home: &Path) -> Code {
    Code::open(&Admission { workspace: root.to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the workspace opens")
        .with_index_home(home.to_path_buf())
}

/// A request for the file, or the folder, with no name and no budget.
pub(super) fn request(file: &str) -> Show {
    Show {
        target: Selector::File { file: WorkspacePath::parse(file).expect("a path") },
        text: None,
        hierarchy: false,
        budget: None,
        after_line: None,
        after_file: None,
        continuation: None,
    }
}

/// The first request of a paged answer: one character of budget, so that each page gives one
/// declaration or one file.
pub(super) fn budgeted(file: &str) -> Show {
    Show { budget: NonZeroU32::new(1), ..request(file) }
}

/// The answer of an outcome that must be answered: an incomplete one fails the test.
pub(super) fn answered(outcome: ShowOutcome) -> ShowAnswer {
    match outcome {
        Outcome::Answered { value, .. } => value,
        other => panic!(
            "an answer was expected: {}",
            serde_json::to_string(&other).expect("the outcome as JSON")
        ),
    }
}

/// The inlined meaning of each declaration of a file answer.
pub(super) fn file_meaning(answer: &ShowAnswer) -> &[InlinedDeclaration] {
    match answer {
        ShowAnswer::File { meaning, .. } => meaning,
        other => panic!("a file answer was expected: {other:?}"),
    }
}

/// Records the meaning of one declaration of `file`, which rests on the text it has now.
pub(super) fn record(home: &Path, root: &Path, file: &str, name: &str, text: &str) {
    let basis = vec![Basis { file: WorkspacePath::parse(file).expect("a path"), digest: digest(text) }];
    let row = meaning_row(file, name, basis);
    let root_text = root.to_str().expect("a UTF-8 folder");
    let mut writer = Writer::open(&database_for(home, root), root_text).expect("the writer opens");
    writer.record_meaning(&row).expect("the fact is written");
}
