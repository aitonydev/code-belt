use super::super::{Ending, settled};
use super::answer::refused;
use super::folder;
use super::subject::Subject;
use crate::{Code, syntax};
use code_contract::{LanguageName, Refusal, Show, ShowOutcome, WorkspacePath};
use std::path::Path;

/// Whether `show` reads the outline of this file from its syntax tree: TypeScript and JavaScript
/// through the Oxc reader, Rust through the parser of rust-analyzer, and Bash, Python, Go, Java and
/// Ruby through Tree-sitter.
pub(super) fn has_outline(file: &WorkspacePath) -> bool {
    matches!(
        syntax::language::of(Path::new(file.as_str())),
        Some(
            LanguageName::TypeScript
                | LanguageName::JavaScript
                | LanguageName::Python
                | LanguageName::Go
                | LanguageName::Java
                | LanguageName::Ruby
                | LanguageName::Rust
                | LanguageName::Bash
        )
    )
}

impl Code {
    pub(super) fn show_folder(&self, request: &Show, subject: Subject<'_>) -> ShowOutcome {
        match subject.name {
            Some(_) => refused(Refusal::TargetFileNotRead {
                file: subject.file.clone(),
                reason: "a folder holds no symbol: ask for its outline without a name".to_owned(),
            }),
            None => settled(
                folder::folder(
                    self.index_home.as_deref(),
                    &self.workspace,
                    request,
                    subject.file,
                )
                .map_err(Ending::from),
            ),
        }
    }
}
