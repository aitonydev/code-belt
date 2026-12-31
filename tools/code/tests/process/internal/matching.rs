//! `match` through the native API, on source files written into a temporary workspace. Of the
//! tier process: it reads files on disk. Every expected answer is written from the
//! source text of its test, and not from the matcher. The tests are in `matching/`, by what they
//! establish.
use ait_core::Outcome;
use code_contract::{
    CaptureName, CaptureRequirement, LanguageName, Match, MatchAnswer, MatchOutcome, ModulePath, Pattern, WorkspacePath,
};

use super::{Admission, Code, SessionPolicy};

#[path = "matching/answers.rs"]
mod answers;
#[path = "matching/languages.rs"]
mod languages;
#[path = "matching/refusals.rs"]
mod refusals;
#[path = "matching/resolution.rs"]
mod resolution;

pub(crate) fn workspace(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a temporary workspace");
    for (path, text) in files {
        write(root.path(), path, text);
    }
    root
}

/// Writes one file of a workspace, with its folder.
pub(crate) fn write(root: &std::path::Path, file: &str, text: &str) {
    let target = root.join(file);
    std::fs::create_dir_all(target.parent().expect("a file has a folder")).expect("the folder of a source file");
    std::fs::write(&target, text).expect("a source file");
}

fn open(root: &tempfile::TempDir) -> Code {
    Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call }).expect("the workspace opens")
}

fn pattern(language: LanguageName, text: &str, requires: &[(&str, &str)]) -> Pattern {
    let requires = requires
        .iter()
        .map(|(capture, module)| CaptureRequirement {
            capture: CaptureName::parse(capture).expect("a capture name"),
            module: ModulePath::parse(module).expect("a module path"),
            declaration: false,
        })
        .collect();
    Pattern::new(language, text, requires).expect("an admitted pattern")
}

fn ask(root: &tempfile::TempDir, pattern: Pattern, scope: Option<&str>) -> MatchOutcome {
    let scope = scope.map(|scope| WorkspacePath::parse(scope).expect("a workspace path"));
    open(root).match_pattern(&Match { pattern, scope, expect: None }, || false)
}

fn answered(outcome: MatchOutcome) -> MatchAnswer {
    match outcome {
        Outcome::Answered { value, .. } => value,
        other => panic!("expected an answer, found {other:?}"),
    }
}
