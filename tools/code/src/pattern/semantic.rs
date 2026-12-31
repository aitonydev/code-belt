//! Resolves required TypeScript captures to their workspace declaration files.

use crate::provider::definition_file;
use ait_core::Outcome;
use code_contract::{Definition, Find, FindAnswer, Gap, ModulePath, Pattern, WorkspacePath};

use super::admit::MatchEnding;
use super::admitted::AdmittedCapture;
use crate::Code;
use crate::workspace::Digests;

pub(crate) fn uses_declaration_modules(pattern: &Pattern) -> bool {
    pattern
        .requires()
        .iter()
        .any(|requirement| requirement.declaration)
}

pub(super) struct Semantic<'a> {
    before: Option<Digests>,
    code: &'a Code,
    stop: &'a dyn Fn() -> bool,
}

impl<'a> Semantic<'a> {
    pub(super) fn begin(code: &'a Code, pattern: &Pattern, stop: &'a dyn Fn() -> bool) -> Result<Self, MatchEnding> {
        let before = uses_declaration_modules(pattern)
            .then(|| snapshot(code.workspace(), stop))
            .transpose()?;
        Ok(Self { before, code, stop })
    }

    pub(super) fn admit_texts(&self, texts: &std::collections::BTreeMap<WorkspacePath, String>) -> Result<(), MatchEnding> {
        if self.before.as_ref().is_some_and(|before| {
            texts
                .iter()
                .any(|(file, text)| before.get(file) != Some(&blake3::hash(text.as_bytes())))
        }) {
            return Err(MatchEnding::workspace_not_read(
                "a searched file disagrees with the semantic snapshot",
            ));
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Result<Option<Digests>, MatchEnding> {
        let Some(before) = self.before else {
            return Ok(None);
        };
        if before != snapshot(self.code.workspace(), self.stop)? {
            return Err(MatchEnding::workspace_not_read(
                "the workspace changed during semantic matching",
            ));
        }
        Ok(Some(before))
    }

    pub(super) fn requires(&self, text: &str, capture: &mut AdmittedCapture, module: &ModulePath) -> Result<bool, Gap> {
        let file = capture.span.file();
        let at = capture.span.start();
        let identifier = crate::workspace::code_identifier_at(text, file, at)
            .ok()
            .flatten();
        if !identifier.is_some_and(|token| capture.bytes == (token.start_byte..token.end_byte)) {
            return Err(gap(
                capture,
                "the required capture is not a single identifier",
            ));
        }
        let wanted = self.required_file(capture, module)?;
        let request = Find::Place { expect: None, file: file.clone(), at };
        let outcome = self.code.find(&request, self.stop);
        let Outcome::Answered { value: FindAnswer::Place { definitions }, .. } = outcome else {
            return Err(gap(
                capture,
                "the declaration module of the capture could not be established",
            ));
        };
        let Some(actual) = definitions.first().and_then(definition_file) else {
            return Err(gap(
                capture,
                "the capture has no workspace definition target",
            ));
        };
        if definitions
            .iter()
            .any(|definition| !in_file(definition, actual))
        {
            return Err(gap(
                capture,
                "the capture has declarations in more than one module",
            ));
        }
        if *actual != wanted {
            return Ok(false);
        }
        capture.module = Some(ModulePath::parse(actual.as_str()).map_err(|_| {
            gap(
                capture,
                "the declaration file cannot be represented as a module path",
            )
        })?);
        Ok(true)
    }
    fn required_file(&self, capture: &AdmittedCapture, module: &ModulePath) -> Result<WorkspacePath, Gap> {
        WorkspacePath::parse(module.as_str())
            .ok()
            .and_then(|file| crate::graph::physical_file(self.code.workspace(), &file).ok())
            .ok_or_else(|| {
                gap(
                    capture,
                    "the required module must name a file in the workspace",
                )
            })
    }
}

fn in_file(definition: &Definition, file: &WorkspacePath) -> bool {
    definition_file(definition) == Some(file)
}

fn gap(capture: &AdmittedCapture, reason: &str) -> Gap {
    crate::answer::no_verdict(
        capture.span.file().clone(),
        vec![capture.span.start()],
        reason.to_owned(),
    )
}

fn snapshot(root: &std::path::Path, stop: &dyn Fn() -> bool) -> Result<Digests, MatchEnding> {
    let captured = crate::workspace::capture(root, stop);
    if stop() {
        return Err(MatchEnding::Cancelled);
    }
    captured.ok_or_else(|| MatchEnding::workspace_not_read("the semantic workspace could not be captured"))
}
