//! How an outgoing-reference question starts: its target is read in the language of its file, and
//! its provider is leased and asked, or the question is answered at once as incomplete while the
//! provider still loads.
use super::Prepared;
use super::input::Inputs;
use super::target_syntax::{Syntax, rust_syntax, source_syntax};
use crate::answer::{Target, uses};
use crate::provider::Language;
use crate::question::Lease;
use crate::shown::PlaceFacts;
use crate::workspace::{self, Occurrence};
use crate::{Code, Ending, answer_failed, declarations};
use code_contract::{Gap, SymbolName, Usage, UsesSymbolOutcome, WorkspacePath};
use std::num::NonZeroU32;

impl Code {
    /// Reads the target and its declarations, and prepares the question for the language of its
    /// file.
    pub(super) fn prepare(
        &self,
        (file, name, line): (&WorkspacePath, &SymbolName, Option<NonZeroU32>),
        usage: Option<Usage>,
        wait: Wait<'_>,
    ) -> Result<Start, Ending> {
        let language = workspace::source_language(file)?;
        if (wait.1)() {
            return Err(Ending::Cancelled);
        }
        let text = workspace::target_text(&self.workspace, file)?;
        let declarations = declarations(file, language, &text, name, line)?;
        match language {
            Language::Rust => self.prepare_rust(file, name, usage, (text, declarations), wait),
            Language::TypeScript | Language::Python | Language::Go | Language::Java | Language::Ruby => {
                let syntax = source_syntax(file, &text)?;
                let source = (text, declarations);
                self.ready((file, usage), language, source, (syntax, None), wait)
            }
        }
    }

    /// The provider of Rust is leased first and kept for the question. A
    /// provider that has not finished loading answers the question at once, with a gap.
    fn prepare_rust(
        &self,
        file: &WorkspacePath,
        name: &SymbolName,
        usage: Option<Usage>,
        (text, declarations): (String, Vec<Occurrence>),
        wait: Wait<'_>,
    ) -> Result<Start, Ending> {
        let (load_bound, stop) = wait;
        let provider = self.lease(Language::Rust, load_bound, stop)?;
        if let Some(reason) = provider.not_ready() {
            let gaps = vec![Gap::ProviderNotReady { file: file.clone(), at: Vec::new(), reason: reason.to_owned() }];
            let waiting = self.not_ready(file, name, (&text, declarations), gaps, provider);
            return waiting.map(|outcome| Start::Waiting(Box::new(outcome)));
        }
        let syntax = rust_syntax(file, &text);
        let (syntax, provider) = provider.or_end(syntax)?;
        let source = (text, declarations);
        self.ready(
            (file, usage),
            Language::Rust,
            source,
            (syntax, Some(provider)),
            wait,
        )
    }

    /// Reads the sources of the question, and gives it the provider that it asks: the one that
    /// outlined the target, or else a new one.
    fn ready(
        &self,
        target: (&WorkspacePath, Option<Usage>),
        language: Language,
        (text, declarations): (String, Vec<Occurrence>),
        (syntax, leased): (Syntax, Option<Lease>),
        (load_bound, stop): Wait<'_>,
    ) -> Result<Start, Ending> {
        let prepared = Prepared::read(
            &self.workspace,
            target,
            language,
            text,
            declarations,
            syntax,
            stop,
        );
        let (prepared, provider) = match leased {
            Some(provider) => provider.or_end(prepared)?,
            None => (prepared?, self.lease(language, load_bound, stop)?),
        };
        Ok(Start::Ready(Box::new(prepared), provider))
    }

    /// The answer of a server that has not finished loading: nothing is examined, and the gap
    /// says why, so the answer is incomplete and never a list that looks whole.
    fn not_ready(
        &self,
        file: &WorkspacePath,
        name: &SymbolName,
        (text, declarations): (&str, Vec<Occurrence>),
        gaps: Vec<Gap>,
        provider: Lease,
    ) -> Result<UsesSymbolOutcome, Ending> {
        let info = provider.info();
        let snapshot = Inputs::read(&self.workspace, file, text, Language::Rust, &|| false);
        provider.give_back(false);
        uses::settle(
            Target { file, name, declarations: &declarations, shown: &[] },
            Vec::new(),
            &PlaceFacts::none(),
            gaps,
            snapshot?.name(),
            info,
        )
        .map_err(answer_failed)
    }
}

/// How long a question waits for a server that loads a workspace, and when it stops.
type Wait<'w> = (std::time::Duration, &'w dyn Fn() -> bool);

/// How a question starts: with everything read and a provider to ask, or already answered
/// because the provider has not finished loading.
pub(super) enum Start {
    Ready(Box<Prepared>, Lease),
    Waiting(Box<UsesSymbolOutcome>),
}
