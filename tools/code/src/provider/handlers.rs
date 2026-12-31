//! A tag key or tag string that spells the target, beside the function that handles it. The
//! compiler links neither to the tagged class; the type of the handler's first parameter does.

use std::collections::BTreeMap;
use std::ops::Range;

use code_contract::WorkspacePath;
use lsp_types::request::GotoTypeDefinition;
use rayon::prelude::*;

use super::failure::{Failure, failed};
use super::runtime::includes_target;
use super::{Provider, Question};
use crate::answer::{Examined, Said};
use crate::session::NoAnswer;
use crate::syntax::handler::{Handler, Handlers};
use crate::workspace::{Candidate, occurrence_at};

const UNNAMED: &str = "a handler names this tag, but it has no parameter whose type the compiler can give";

impl Provider {
    /// Confirms each occurrence that the provider defined elsewhere, or not at all, as a tag of
    /// a handler whose parameter has the target's type.
    pub(super) fn typed_handlers(
        &mut self,
        question: &Question<'_>,
        texts: &BTreeMap<WorkspacePath, Candidate>,
        examined: &mut BTreeMap<WorkspacePath, Vec<Examined>>,
    ) -> Result<(), Failure> {
        let elsewhere = |site: &Examined| matches!(site.said, Said::Defined(_));
        let candidates = question.candidates;
        let files: Vec<_> = examined
            .iter_mut()
            .filter(|(_, sites)| sites.iter().any(elsewhere))
            .filter_map(|(file, sites)| {
                Some((
                    file,
                    &candidates.get(file).or_else(|| texts.get(file))?.text,
                    sites,
                ))
            })
            .collect();
        let handlers: Vec<_> = files
            .par_iter()
            .map(|(file, text, _)| Handlers::of(text, file))
            .collect();
        for ((file, text, sites), handlers) in files.into_iter().zip(handlers) {
            for site in sites.iter_mut().filter(|site| elsewhere(site)) {
                let handler = handlers.at(site.occurrence.start_byte);
                if let Some(said) = self.typed_handler(question, file, text, handler)? {
                    site.said = said;
                }
            }
        }
        Ok(())
    }

    /// What one tag says when it names a handler: confirmed by the parameter's type, or a gap
    /// when the handler has no parameter to ask about.
    fn typed_handler(
        &mut self,
        question: &Question<'_>,
        file: &WorkspacePath,
        text: &str,
        handler: Option<&Handler>,
    ) -> Result<Option<Said>, Failure> {
        Ok(match handler {
            None => None,
            Some(Handler::Unnamed) => Some(Said::Failed(UNNAMED.to_owned())),
            Some(Handler::Parameter(parameter)) => self
                .types_as_target(question, file, text, parameter.clone())?
                .then_some(Said::TypedHandler),
        })
    }

    /// Whether the compiler gives the parameter at `range` the target as its type.
    fn types_as_target(
        &mut self,
        question: &Question<'_>,
        file: &WorkspacePath,
        text: &str,
        range: Range<usize>,
    ) -> Result<bool, Failure> {
        let at = occurrence_at(text, range.start, range.end).map_err(failed)?;
        match self.navigate::<GotoTypeDefinition>(file, &at, question.stop) {
            Ok(types) => Ok(includes_target(question, &types)),
            Err(NoAnswer::Stopped) => Err(Failure::Cancelled),
            Err(NoAnswer::Failed(..)) => Ok(false),
        }
    }
}
