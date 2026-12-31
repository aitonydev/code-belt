//! The native runnable projection of the Rust language provider. Suggested commands and their
//! environment are neither represented here nor executed.

use lsp_types::request::Request;
use lsp_types::{LocationLink, TextDocumentIdentifier};
use serde::{Deserialize, Serialize};

use super::{Language, Question};
use super::{
    Provider,
    failure::{Failure, replay_modified},
};
use crate::workspace::{Digests, Occurrence};
use code_contract::{EvidenceSource, Gap, Limit, Origin, Runnable, WorkspacePath};

mod projection;
mod toolchain;
pub(crate) use toolchain::runnables as toolchain_runnables;

#[derive(Clone, Default)]
pub(crate) struct RunnableEvidence {
    pub(crate) runnables: Vec<Runnable>,
    pub(crate) gaps: Vec<Gap>,
    pub(crate) limits: Vec<Limit>,
    pub(crate) read: Digests,
    // Native selections of macro-generated tests may name no source declaration.
    unplaced: Vec<(std::ops::RangeInclusive<usize>, Gap)>,
}

impl RunnableEvidence {
    fn missing(file: &WorkspacePath, reason: &str) -> Self {
        Self { gaps: vec![projection::no_verdict(file, None, reason)], ..Self::default() }
    }

    fn selected(&self, file: &WorkspacePath, declarations: &[Occurrence]) -> Result<Self, Failure> {
        let selected = declarations
            .iter()
            .map(|at| at.span(file))
            .collect::<Result<std::collections::HashSet<_>, _>>()
            .map_err(super::failure::failed)?;
        let runnables = self
            .runnables
            .iter()
            .filter(|entry| selected.contains(&entry.declaration))
            .cloned()
            .collect();
        let mut gaps: Vec<_> = self
            .gaps
            .iter()
            .filter(|gap| match gap {
                Gap::NoVerdict { at, .. } | Gap::ProviderNotReady { at, .. } => {
                    at.is_empty()
                        || at
                            .iter()
                            .any(|at| selected.iter().any(|span| span.start() == *at))
                }
                _ => true,
            })
            .cloned()
            .collect();
        gaps.extend(
            self.unplaced
                .iter()
                .filter(|(extent, _)| {
                    declarations
                        .iter()
                        .any(|at| extent.contains(&at.start_byte))
                })
                .map(|(_, gap)| gap.clone()),
        );
        Ok(Self { runnables, gaps, limits: self.limits.clone(), read: self.read.clone(), ..Self::default() })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NativeRunnable {
    pub(super) label: String,
    pub(super) kind: String,
    pub(super) location: Option<LocationLink>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    text_document: TextDocumentIdentifier,
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<lsp_types::Position>,
}

enum Runnables {}

impl Request for Runnables {
    type Params = Params;
    type Result = Vec<NativeRunnable>;
    const METHOD: &'static str = "experimental/runnables";
}

impl Provider {
    pub(crate) fn runnables_for(
        &mut self,
        question: &Question<'_>,
        evidence: &mut super::Evidence,
    ) -> Result<RunnableEvidence, Failure> {
        let file = question.target_file;
        if !self.serves(Language::Rust) {
            let text = &question
                .candidates
                .get(file)
                .ok_or_else(|| super::failure::failed("the runnable target has no source snapshot"))?
                .text;
            let runnables = toolchain::runnables(file, text, question.declarations);
            return Ok(RunnableEvidence { runnables, ..RunnableEvidence::default() });
        }
        if let Some(reason) = self.not_ready() {
            return Ok(RunnableEvidence::missing(file, reason));
        }
        if !self.resolution_is_current(None) {
            return Ok(RunnableEvidence::missing(
                file,
                "the Rust project configuration changed under the runnable query",
            ));
        }
        let text = &question
            .candidates
            .get(file)
            .ok_or_else(|| super::failure::failed("the runnable target has no source snapshot"))?
            .text;
        if let Some((known, all)) = &evidence.runnables
            && known == file
        {
            return all.selected(file, question.declarations);
        }
        let all = self.runnable_evidence(file, text, question.stop)?;
        let selected = all.selected(file, question.declarations)?;
        evidence.runnables = Some((file.clone(), all));
        Ok(selected)
    }

    fn runnable_evidence(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<RunnableEvidence, Failure> {
        let result = self.read_runnable_evidence(file, text, stop);
        if let Some(reason) = result
            .as_ref()
            .err()
            .and_then(super::failure::loading_failure)
        {
            self.not_ready = Some(reason.to_owned());
        }
        scoped_result(file, result)
    }

    fn read_runnable_evidence(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<RunnableEvidence, Failure> {
        let outline =
            crate::syntax::outline::kept(text, file).ok_or_else(|| super::failure::failed("the source could not be parsed"))?;
        let declarations: Vec<_> = outline
            .walk()
            .into_iter()
            .map(|(_, item)| projection::Declaration { name: item.start..item.end, extent: item.node.0..item.node.1 })
            .collect();
        let origin = Origin { source: EvidenceSource::LanguageProvider, program: self.info() };
        let values = self.native_runnables(file, text, None, stop)?;
        let mut evidence = projection::project(&self.home, file, text, &declarations, &origin, values);
        if let Some(digest) = self.project_digest {
            evidence.read.insert(
                WorkspacePath::parse(super::rust_project::FILE).map_err(|error| super::failure::failed(error.to_string()))?,
                digest,
            );
        }
        if !self.resolution_is_current(None) {
            evidence.gaps.push(projection::no_verdict(
                file,
                None,
                "the Rust project configuration changed under the runnable query",
            ));
        }
        Ok(evidence)
    }

    pub(super) fn native_runnables(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        position: Option<lsp_types::Position>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<NativeRunnable>, Failure> {
        self.open(file, text, stop)?;
        let params = Params { text_document: TextDocumentIdentifier { uri: self.uri(file)? }, position };
        replay_modified(|| self.session.request::<Runnables>(params.clone(), stop)).map_err(Failure::from)
    }
}

fn scoped_result(file: &WorkspacePath, result: Result<RunnableEvidence, Failure>) -> Result<RunnableEvidence, Failure> {
    match result {
        Ok(value) => Ok(value),
        Err(Failure::Cancelled) => Err(Failure::Cancelled),
        Err(Failure::Refused(refusal) | Failure::Transient(refusal)) => {
            let detail = format!("native runnable evidence: {refusal}");
            let reason = ait_core::redact::redact(&detail);
            Ok(RunnableEvidence::missing(file, reason.text()))
        }
    }
}

#[cfg(test)]
#[path = "runnables/failure_tests.rs"]
mod failures;
