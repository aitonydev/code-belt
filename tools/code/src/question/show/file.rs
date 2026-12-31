use super::super::{Ending, settled};
use super::answer::{refused, schema_profile};
use super::continuation;
use super::snippet;
use super::subject::Subject;
use crate::provider::{LOAD_BOUND, Profile};
use crate::session::service;
use crate::{Code, format_queries, syntax, workspace};
use ait_core::Outcome;
use code_contract::{Refusal, Selector, Show, ShowAnswer, ShowOutcome, WorkspacePath};
use std::path::Path;

impl Code {
    /// What a symbol is, or what a file, a folder or a snippet holds.
    pub fn show(&self, request: &Show) -> ShowOutcome {
        if request.continuation.is_some()
            && (request.hierarchy
                || request.text.is_some()
                || !matches!(
                    request.target,
                    Selector::File { .. } | Selector::Folder { .. }
                ))
        {
            return refused(Refusal::StaleContinuation {});
        }
        match (&request.target, &request.text) {
            (Selector::Snippet { language }, _) => snippet::show_snippet(language, request),
            (_, Some(_)) => refused(Refusal::TextNeedsSnippet {}),
            (target, None) => Subject::of(target).map_or_else(
                || refused(Refusal::ShowTargetNotSupported { selector: target.clone() }),
                |subject| {
                    if request.hierarchy {
                        return self
                            .kept(|| service::Question::Show(request.clone()), &|| false)
                            .unwrap_or_else(|| settled(self.show_hierarchy(subject, LOAD_BOUND)));
                    }
                    if matches!(target, Selector::Folder { .. }) || self.workspace.join(subject.file.as_str()).is_dir() {
                        return self.show_folder(request, subject);
                    }
                    self.show_file(request, subject)
                },
            ),
        }
    }

    /// What a file holds: the outline of a file of a format, or of a language.
    fn show_file(&self, request: &Show, subject: Subject<'_>) -> ShowOutcome {
        if let Some(format) = syntax::formats::Format::of(Path::new(subject.file.as_str())) {
            return self.show_document(request, subject, format);
        }
        match self.shown(request, subject) {
            Ok((answer, gaps)) => Outcome::settle(answer, 1, gaps),
            Err(refusal) => refused(continuation::unreadable(request, refusal)),
        }
    }

    fn show_document(&self, request: &Show, subject: Subject<'_>, format: syntax::formats::Format) -> ShowOutcome {
        if request.continuation.is_some() {
            return refused(Refusal::StaleContinuation {});
        }
        let source = match workspace::text(&self.workspace, subject.file) {
            Ok(source) => source,
            Err(reason) => {
                return refused(Refusal::TargetFileNotRead { file: subject.file.clone(), reason });
            }
        };
        let sql = workspace::sql_dialect(&self.workspace, subject.file, format);
        let outcome = format_queries::show(format, subject, &source, sql).map_err(Ending::from);
        let Some(profile) = schema_profile(format.language_name()).filter(|_| subject.name.is_none()) else {
            return settled(outcome);
        };
        settled(self.schema_show(outcome, subject.file, &source, profile))
    }

    fn schema_show(
        &self,
        outcome: Result<ShowOutcome, Ending>,
        file: &WorkspacePath,
        source: &str,
        profile: &'static Profile,
    ) -> Result<ShowOutcome, Ending> {
        let mut outcome = outcome?;
        if !matches!(
            &outcome,
            Outcome::Answered { value: ShowAnswer::File { .. }, .. }
                | Outcome::Incomplete { value: ShowAnswer::File { .. }, .. }
        ) {
            return Ok(outcome);
        }
        let mut provider = self.lease_profile(profile, LOAD_BOUND, &|| false)?;
        let findings = provider.schema_findings(file, source, &|| false);
        provider.give_back(crate::question::leaves_it_fit(&findings));
        let findings = findings?;
        if let Outcome::Answered { value: ShowAnswer::File { validation, .. }, .. }
        | Outcome::Incomplete { value: ShowAnswer::File { validation, .. }, .. } = &mut outcome
        {
            *validation = findings;
        }
        Ok(outcome)
    }
}
