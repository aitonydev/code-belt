//! Questions asked ahead. `unused` asks the references at each declaration of a file, and `refs` and
//! `change rename` ask what each place that spells the name means: 2,539 places for one method of Ruff.
//! A server answers a window of them in about a third of the time (see `session::protocol::pipeline`).
//! A definition in a stable project can serve several declarations of the same spelling.

use std::collections::BTreeMap;

use code_contract::WorkspacePath;
use lsp_types::request::{GotoDefinition, References};
use lsp_types::{GotoDefinitionParams, PartialResultParams, ReferenceContext, ReferenceParams, WorkDoneProgressParams};

use super::Provider;
use super::failure::Failure;
use crate::workspace::{Candidate, Occurrence};

/// How many declarations are asked at once, and so how many requests are in flight. The measured
/// gain is 3.0 times at 4 and 3.7 times at 16.
pub(crate) const AHEAD: usize = 16;

/// Retain previous definition windows only within this conversation.
pub(super) const REUSE_PLACES: usize = 32_768;

/// One question asked ahead: the place of a declaration, and the files that spell its name.
pub(crate) struct Ahead<'a> {
    pub file: &'a WorkspacePath,
    pub place: (u32, u32),
    pub candidates: &'a BTreeMap<WorkspacePath, Candidate>,
}

impl Provider {
    /// Asks the references at each declaration in `ahead`, many at a time. The files
    /// that spell each name are given to the server first, as `ask` gives them: a file outside
    /// the server's project is known to it only when it is open. A request that failed is not
    /// kept, and `list` asks it alone, so its failure is reported there.
    pub(crate) fn prefetch_references(&mut self, ahead: &[Ahead<'_>], stop: &dyn Fn() -> bool) -> Result<(), Failure> {
        self.prefetched.clear();
        if ahead.is_empty() || self.not_ready().is_some() {
            return Ok(());
        }
        // As in `ask`: a server that is still loading is a reason, not a failure.
        let asked = self.references_ahead(ahead, stop);
        self.stable(asked).map(drop)
    }

    fn references_ahead(&mut self, ahead: &[Ahead<'_>], stop: &dyn Fn() -> bool) -> Result<(), Failure> {
        for one in ahead {
            for (file, candidate) in one.candidates {
                self.open_candidate(file, candidate, stop)?;
            }
        }
        let params = ahead
            .iter()
            .map(|one| {
                Ok(ReferenceParams {
                    text_document_position: self.position(one.file, one.place)?,
                    work_done_progress_params: WorkDoneProgressParams::default(),
                    partial_result_params: PartialResultParams::default(),
                    context: ReferenceContext { include_declaration: true },
                })
            })
            .collect::<Result<Vec<_>, Failure>>()?;
        let answers = self
            .session
            .request_pipelined::<References>(params, AHEAD, stop)?;
        for (one, answer) in ahead.iter().zip(answers) {
            if let Some(found) = answer {
                self.prefetched
                    .insert((one.file.clone(), one.place), found.unwrap_or_default());
            }
        }
        Ok(())
    }

    /// Asks what each of `places` is defined as, many at a time. As above, a request that failed is not
    /// kept: `definitions` asks it alone and reports why.
    pub(super) fn definitions_ahead(
        &mut self,
        places: &[(&WorkspacePath, &Occurrence)],
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        if self.defined.len() > REUSE_PLACES {
            self.defined.clear();
        }
        let places: Vec<_> = places
            .iter()
            .copied()
            .filter(|(file, at)| !self.defined.contains_key(&((*file).clone(), at.place())))
            .collect();
        let mut first = places
            .iter()
            .map(|(file, at)| self.definition_params(file, at))
            .collect::<Result<Vec<_>, Failure>>()?;
        // tsrs checks the types around a place in as many checkers as it has requests at that moment.
        // One request alone leaves them checked for the others: a third less of its processor time
        // for the 168 places of one function, in the same wall time (29 December 2026).
        let rest = first.split_off(
            first
                .len()
                .min(usize::from(self.serves(super::Language::TypeScript))),
        );
        let mut answers = Vec::with_capacity(places.len());
        for params in [first, rest]
            .into_iter()
            .filter(|params| !params.is_empty())
        {
            answers.extend(
                self.session
                    .request_pipelined::<GotoDefinition>(params, AHEAD, stop)?,
            );
        }
        for ((file, at), answer) in places.iter().zip(answers) {
            if let Some(answer) = answer {
                self.defined.insert(((*file).clone(), at.place()), answer);
            }
        }
        Ok(())
    }

    pub(super) fn definition_params(&self, file: &WorkspacePath, at: &Occurrence) -> Result<GotoDefinitionParams, Failure> {
        Ok(GotoDefinitionParams {
            text_document_position_params: self.place(file, at)?,
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
    }
}
