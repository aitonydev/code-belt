//! Standard implementation navigation, retaining declaration bytes in the refs snapshot.
use super::failure::{Failure, failed};
use super::listing::listed_only;
use super::text::{Lines, span_of};
use super::{Provider, Question};
use crate::session::Budget;
use crate::workspace::Occurrence;
use crate::{syntax, workspace};
use code_contract::{Declaration, Gap, ProviderStage, Refusal, SymbolKind, WorkspacePath};
use lsp_types::Range;
use lsp_types::request::GotoImplementation;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

impl Provider {
    /// The implementations of the declarations, and a gap for each one that lies outside the
    /// workspace: Code Belt reads no file there, so it cannot name that declaration, and the
    /// declaration may be what a trait of a dependency requires. No answer is a gap too, so the
    /// references that the server gave before stay.
    pub(super) fn implementations_in(
        &mut self,
        question: &Question<'_>,
        named: &mut BTreeMap<WorkspacePath, blake3::Hash>,
    ) -> Result<(Vec<Declaration>, Vec<Gap>), Failure> {
        let mut declarations = BTreeMap::new();
        let mut gaps = Vec::new();
        if !self.names_implementations(question)? {
            return Ok((Vec::new(), gaps));
        }
        for at in question.declarations {
            // tsrs needs minutes for an interface of thousands of uses. Its request is cancelled
            // before its bound ends, because a request that reaches its bound ends the server.
            let limit = Budget::after(self.profile.request_bound * 9 / 10);
            let stop = || (question.stop)() || limit.left().is_zero();
            let (found, gap) = match self.implementations_at(question, named, at, &stop) {
                Ok(found) => found,
                Err(failure) => {
                    let reason = why_unnamed(failure, (question.stop)())?;
                    gaps.push(unknown(question.target_file, at, reason));
                    break;
                }
            };
            declarations.extend(found.into_iter().map(|found| (found.span.clone(), found)));
            gaps.extend(gap);
        }
        declarations.retain(|span, _| {
            !question
                .declarations
                .iter()
                .any(|at| (span.file(), span.start()) == (question.target_file, at.position))
        });
        Ok((declarations.into_values().collect(), gaps))
    }

    /// Whether the server names implementations and the target can have them.
    fn names_implementations(&self, question: &Question<'_>) -> Result<bool, Failure> {
        Ok(self.capabilities.offers_implementation()
            && (self.serves(super::Language::Rust) || has_implementation_relation(question)?))
    }

    /// The implementations of one declaration, and the gap of those outside the workspace.
    fn implementations_at(
        &mut self,
        question: &Question<'_>,
        named: &mut BTreeMap<WorkspacePath, blake3::Hash>,
        at: &Occurrence,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Vec<Declaration>, Option<Gap>), Failure> {
        let places = self.navigate_named::<GotoImplementation>(question.target_file, at, stop)?;
        let mut found = Vec::new();
        let mut outside = Vec::new();
        for (file, range) in places {
            match file {
                Ok(file) => found.extend(self.implementation(question, named, &file, range)?),
                Err(path) => outside.push(path),
            }
        }
        Ok((found, outside_gap(question.target_file, at, outside)))
    }

    /// The declaration at one place that the navigation names, read from the snapshot or else
    /// from the disk, whose hash joins `named`. In TypeScript a place that the syntax tree does
    /// not declare, such as an import alias, is none.
    fn implementation(
        &self,
        question: &Question<'_>,
        named: &mut BTreeMap<WorkspacePath, blake3::Hash>,
        file: &WorkspacePath,
        range: Range,
    ) -> Result<Option<Declaration>, Failure> {
        let text = question
            .candidates
            .get(file)
            .map(|candidate| std::sync::Arc::clone(&candidate.text))
            .map_or_else(
                || workspace::text(&self.root, file).map(std::sync::Arc::from),
                Ok,
            )
            .map_err(failed)?;
        named
            .entry(file.clone())
            .or_insert_with(|| blake3::hash(text.as_bytes()));
        let lines = Lines::of(&text);
        let span = span_of(file, &lines, range).ok_or_else(|| failed("an implementation has invalid source positions"))?;
        let at = (range.start.line, range.start.character);
        let occurrence = listed_only(&text, &BTreeMap::from([(at, at.1)]), &[])
            .map_err(failed)?
            .pop()
            .ok_or_else(|| failed("an implementation has no source position"))?;
        if self.serves(super::Language::TypeScript)
            && !syntax::outline::kept(&text, file)
                .ok_or_else(|| failed("an implementation source could not be parsed"))?
                .walk()
                .iter()
                .any(|(_, item)| item.start == occurrence.start_byte)
        {
            return Ok(None);
        }
        Ok(Some(Declaration { span, line_text: occurrence.line_text }))
    }
}

/// Why the server did not name the implementations, unless the caller `stopped` the question or the
/// answer that it gave cannot be read.
fn why_unnamed(failure: Failure, stopped: bool) -> Result<String, Failure> {
    match failure {
        Failure::Cancelled if !stopped => Ok("the language server did not name the implementations in time".to_owned()),
        Failure::Refused(Refusal::ProviderFailed { stage: ProviderStage::Request, detail }) => Ok(detail),
        failure => Err(failure),
    }
}

/// The gap of a declaration whose implementations the server did not give.
fn unknown(file: &WorkspacePath, at: &Occurrence, reason: String) -> Gap {
    Gap::NoVerdict { file: file.clone(), at: vec![at.position], reason, missing_target: None }
}

/// One gap for the implementations of a declaration that lie outside the workspace, such as the
/// ones of the standard library that a type alias or a trait on a standard type brings.
fn outside_gap(file: &WorkspacePath, at: &Occurrence, mut outside: Vec<String>) -> Option<Gap> {
    outside.sort();
    let first = outside.first()?;
    let reason = format!(
        "{} implementation{} outside the workspace, the first in {first}",
        outside.len(),
        if outside.len() == 1 { " is" } else { "s are" },
    );
    Some(unknown(file, at, reason))
}

/// TypeScript's navigation also returns import aliases for values. Only declaration kinds
/// that can be implemented or overridden belong to Code Belt's implementation relation.
fn has_implementation_relation(question: &Question<'_>) -> Result<bool, Failure> {
    let text = &question
        .candidates
        .get(question.target_file)
        .ok_or_else(|| failed("the implementation target has no source snapshot"))?
        .text;
    let outline = syntax::outline::kept(text, question.target_file)
        .ok_or_else(|| failed("the implementation target could not be parsed"))?;
    // An implementation of a Go alias is one of the aliased type: none depends on the alias's name.
    let go = super::Language::of(Path::new(question.target_file.as_str())) == Some(super::Language::Go);
    let aliases = if go {
        syntax::go_alias_names(text)
    } else {
        BTreeSet::new()
    };
    Ok(outline.walk().iter().any(|(_, item)| {
        let eligible = match item.kind {
            // gopls accepts type and method declarations. A struct field
            // is a variable, even when its type has methods.
            SymbolKind::Property => !go,
            SymbolKind::Class | SymbolKind::Interface | SymbolKind::Method | SymbolKind::TypeAlias => true,
            _ => false,
        };
        eligible
            && question
                .declarations
                .iter()
                .any(|at| at.start_byte == item.start && !aliases.contains(&at.start_byte))
    }))
}
