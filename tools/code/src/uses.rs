//! One outgoing-reference question, from its source population to its settled answer.
mod chain;
mod input;
mod population;
mod start;
mod target_syntax;
use crate::answer::{Target, uses};
use crate::provider::{LOAD_BOUND, Language, UsesQuestion};
use crate::question::steady;
use crate::session::service;
use crate::shown::{PlaceFacts, Text};
use crate::workspace::Occurrence;
use crate::{Code, Ending, answer_failed, settled_answer};
use code_contract::{Refusal, ShownDeclaration, Usage, Uses, UsesSymbolOutcome, WorkspacePath, admit_depth};
use input::Inputs;
use population::population;
use start::Start;
use std::path::Path;
use target_syntax::Syntax;

impl Code {
    /// Outgoing references for TypeScript, JavaScript and Rust under the selected session lifetime.
    pub(crate) fn uses(&self, request: &Uses, stop: impl Fn() -> bool) -> UsesSymbolOutcome {
        settled_answer(steady(|| self.uses_within(request, LOAD_BOUND, &stop)))
    }

    /// [`Code::uses`], waiting at most `load_bound` for a server that loads a workspace.
    pub(crate) fn uses_within(
        &self,
        request: &Uses,
        load_bound: std::time::Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<UsesSymbolOutcome, Ending> {
        request.target.symbol()?;
        admit_depth(request.usage, request.depth)?;
        self.kept(|| service::Question::Uses(request.clone()), stop)
            .map_or_else(|| self.answer_uses(request, load_bound, stop), Ok)
    }

    fn answer_uses(
        &self,
        request: &Uses,
        load_bound: std::time::Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<UsesSymbolOutcome, Ending> {
        if let Some(depth) = admit_depth(request.usage, request.depth)? {
            return self.uses_chain(request, depth, load_bound, stop);
        }
        let symbol @ (file, name, _) = request.target.symbol()?;
        let (mut prepared, mut provider) = match self.prepare(symbol, request.usage, (load_bound, stop))? {
            Start::Ready(prepared, provider) => (prepared, provider),
            Start::Waiting(outcome) => return Ok(*outcome),
        };
        let result = provider.uses_in(UsesQuestion {
            file,
            text: &prepared.text,
            population: std::mem::take(&mut prepared.population),
            initial: &prepared.inputs.files,
            stop,
        });
        let info = provider.info();
        provider.give_back(crate::question::leaves_it_fit(&result));
        let examined = result?;
        Ending::check_stop(stop)?;
        let snapshot = prepared.inputs.finish(&self.workspace, file, stop)?;
        uses::settle(
            Target { file, name, declarations: &prepared.declarations, shown: &prepared.shown },
            examined,
            &prepared.facts,
            prepared.inputs.gaps,
            snapshot,
            info,
        )
        .map_err(answer_failed)
    }
}

struct Prepared {
    text: String,
    declarations: Vec<Occurrence>,
    shown: Vec<ShownDeclaration>,
    population: Vec<(Occurrence, bool)>,
    facts: PlaceFacts,
    inputs: Inputs,
}

impl Prepared {
    fn read(
        root: &Path,
        (file, usage): (&WorkspacePath, Option<Usage>),
        language: Language,
        text: String,
        declarations: Vec<Occurrence>,
        syntax: Syntax,
        stop: &dyn Fn() -> bool,
    ) -> Result<Self, Ending> {
        let not_read = |reason: String| Refusal::TargetFileNotRead { file: file.clone(), reason };
        let Syntax { outline, identifiers, facts } = syntax;
        let shown = Text::new(file, &text)
            .shown(&outline, &declarations)
            .map_err(answer_failed)?;
        let population = population(&text, &outline, &declarations, identifiers)
            .map_err(not_read)?
            .into_iter()
            .filter(|(occurrence, _)| usage.is_none_or(|usage| facts.usage_at(occurrence.start_byte) == usage))
            .collect();
        let inputs = Inputs::read(root, file, &text, language, stop)?;
        Ok(Self { text, declarations, shown, population, facts, inputs })
    }
}
