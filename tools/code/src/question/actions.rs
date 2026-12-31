use std::collections::BTreeMap;
use std::path::Path;

use ait_core::{Effected, Outcome};
use code_contract::{
    ChangeAction, ChangeActionList, ChangeActionListAnswer, ChangeActionListOutcome, ChangeActionOutcome, ChangeGap,
    ChangeImports, ChangeImportsOutcome, ChangeIntent, ChangePlan, ChangeRefusal, ListedAction, Span, WorkspacePath,
};
use lsp_types::CodeActionOrCommand;

use crate::provider::components::{self, REFACTORING};
use crate::provider::{LOAD_BOUND, Language, Provider, RUFF, Replacement, range_of};
use crate::{Code, change, workspace};

use super::{Ending, settled, unchanged};

impl Code {
    pub(crate) fn change_action_list(&self, request: &ChangeActionList, stop: impl Fn() -> bool) -> ChangeActionListOutcome {
        settled(self.list_actions(request, &stop))
    }

    fn list_actions(&self, request: &ChangeActionList, stop: &dyn Fn() -> bool) -> Result<ChangeActionListOutcome, Ending> {
        let file = request.span.file();
        let text = workspace::target_text(&self.workspace, file)?;
        let language = workspace::source_language(file)?;
        let range = range_of(&text, &request.span)?;
        let (mut actions, info) = self.ask_provider(language, stop, |provider| {
            provider
                .code_actions(file, &text, range, None, stop)?
                .iter()
                .map(|action| Ok(listed_action(action, provider.action_name(action)?)))
                .collect::<Result<Vec<_>, crate::provider::Failure>>()
        })?;
        let mut gaps = Vec::new();
        if language == Language::TypeScript && components::is_selected() {
            actions.extend(self.refactorings(&request.span, &text, stop)?);
        } else if language == Language::TypeScript && is_selection(&request.span) {
            let gap = crate::answer::no_verdict(file.clone(), vec![request.span.start()], "For extraction actions, install code-node and set CODE_BELT_COMPONENTS_DIR to the verified TypeScript 6 bundle".to_owned());
            gaps.push(ChangeGap::Search { gap });
        }
        Ok(Outcome::settle(
            ChangeActionListAnswer { actions, provider: info },
            1,
            gaps,
        ))
    }

    pub(crate) fn change_action(&self, request: &ChangeAction, stop: impl Fn() -> bool) -> ChangeActionOutcome {
        settled(self.action(request, &stop))
    }

    fn action(&self, request: &ChangeAction, stop: &dyn Fn() -> bool) -> Result<ChangeActionOutcome, Ending> {
        let plan = self.action_plan(&request.span, &request.action, stop)?;
        self.settle_plan(plan, request.apply, stop)
    }

    /// Settles a plan: it is only planned unless `apply` is set, and an applied plan is committed
    /// with its receipts.
    fn settle_plan(&self, plan: ChangePlan, apply: bool, stop: &dyn Fn() -> bool) -> Result<ChangeActionOutcome, Ending> {
        if !apply || plan.edits.is_empty() {
            return Ok(change::planned_outcome(plan));
        }
        let settled = self.commit(&plan, stop)?;
        Ok(Outcome::settle(
            Effected::Applied { done: settled.done },
            settled.population,
            settled.gaps,
        ))
    }

    fn action_plan(&self, span: &Span, name: &str, stop: &dyn Fn() -> bool) -> Result<ChangePlan, Ending> {
        let file = span.file();
        let text = workspace::target_text(&self.workspace, file)?;
        let language = workspace::source_language(file)?;
        let (mut edits, info) = if language == Language::TypeScript && name.starts_with(REFACTORING) {
            self.refactoring_edits(span, &text, name, stop)?
        } else {
            self.ask_provider(language, stop, |provider| {
                provider.edit_for_action(file, &text, span, name, stop)
            })?
        };
        self.keep_java_layout(&mut edits, stop)?;
        plan_from_edits(
            &self.workspace,
            &edits,
            info,
            ChangeIntent::Action { span: span.clone(), action: name.to_owned() },
        )
    }

    pub(crate) fn change_imports(&self, request: &ChangeImports, stop: impl Fn() -> bool) -> ChangeImportsOutcome {
        settled(self.imports(request, &stop))
    }

    fn imports(&self, request: &ChangeImports, stop: &dyn Fn() -> bool) -> Result<ChangeImportsOutcome, Ending> {
        let plan = self.imports_plan(&request.file, stop)?;
        self.settle_plan(plan, request.apply, stop)
    }

    fn imports_plan(&self, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<ChangePlan, Ending> {
        let text = workspace::target_text(&self.workspace, file)?;
        let language = workspace::source_language(file)?;
        let organized = |provider: &mut Provider| provider.edit_for_imports(file, &text, stop);
        let (edits, info) = match language {
            Language::Rust => {
                let (edits, info) = change::unused_imports(&self.workspace, file, &text, stop)?;
                (Some(edits), info)
            }
            Language::Python => match self.isort_settings(file) {
                Some(settings) => self.isorted(file, &text, &settings, stop)?,
                None => super::leasing::ask_leased(
                    self.lease_profile(&RUFF, LOAD_BOUND, stop)?,
                    false,
                    organized,
                )?,
            },
            Language::TypeScript | Language::Go | Language::Java | Language::Ruby => {
                self.ask_provider(language, stop, organized)?
            }
        };
        let edits = edits.ok_or_else(|| {
            change::refused(ChangeRefusal::UnsupportedWriter {
                reason: format!("{} offers no source.organizeImports action", info.name),
            })
        })?;
        plan_for_imports(&self.workspace, (file, &text), &edits, info)
    }
}

fn listed_action(action: &CodeActionOrCommand, name: String) -> ListedAction {
    let (title, kind, has_edit, has_command) = match action {
        CodeActionOrCommand::Command(command) => (command.title.clone(), None, false, true),
        CodeActionOrCommand::CodeAction(action) => (
            action.title.clone(),
            action.kind.as_ref().map(|kind| kind.as_str().to_owned()),
            action.edit.is_some(),
            action.command.is_some(),
        ),
    };
    ListedAction { name, title, kind, has_edit, has_command }
}

/// The plan that organizes the imports of `file`, which holds `text`; it has no edit when they are
/// in order already.
fn plan_for_imports(
    root: &Path,
    (file, text): (&WorkspacePath, &str),
    edits: &BTreeMap<WorkspacePath, Vec<Replacement>>,
    provider: code_contract::Provider,
) -> Result<ChangePlan, Ending> {
    let intent = ChangeIntent::Imports { file: file.clone() };
    if !in_order(file, text, edits)? {
        return plan_from_edits(root, edits, provider, intent);
    }
    let texts = BTreeMap::from([(
        file.clone(),
        (text.to_owned(), blake3::hash(text.as_bytes())),
    )]);
    sealed_plan(root, &BTreeMap::new(), &texts, provider, intent)
}

/// Whether the edits leave `file`, whose imports they organize, as it is: a server may write the
/// lines that stand there again.
fn in_order(file: &WorkspacePath, text: &str, edits: &BTreeMap<WorkspacePath, Vec<Replacement>>) -> Result<bool, Ending> {
    let Some(own) = edits.get(file) else {
        return Ok(edits.is_empty());
    };
    Ok(edits.len() == 1 && change::edited_text(file, text, own)? == text)
}

fn plan_from_edits(
    root: &Path,
    edits: &BTreeMap<WorkspacePath, Vec<Replacement>>,
    provider: code_contract::Provider,
    intent: ChangeIntent,
) -> Result<ChangePlan, Ending> {
    if edits.is_empty() {
        return Err(change::refused(ChangeRefusal::UnsupportedWriter {
            reason: "the provider action returned no text edits".to_owned(),
        })
        .into());
    }
    let texts = change::texts_for_edits(root, edits)?;
    sealed_plan(root, edits, &texts, provider, intent)
}

/// The plan of a provider's edits over the texts they were placed in, sealed by a snapshot that
/// names each of those files as it was read.
pub(super) fn sealed_plan(
    root: &Path,
    edits: &BTreeMap<WorkspacePath, Vec<Replacement>>,
    texts: &change::Texts,
    provider: code_contract::Provider,
    intent: ChangeIntent,
) -> Result<ChangePlan, Ending> {
    let digests = texts
        .iter()
        .map(|(file, (_, digest))| (file.clone(), *digest))
        .collect();
    let snapshot = unchanged(root, &digests)?;
    Ok(change::plan(edits, texts, snapshot, provider, intent))
}

/// A point request covers one scalar in the CLI and wire representation.
fn is_selection(span: &Span) -> bool {
    span.start().line != span.end().line || span.end().column.get().abs_diff(span.start().column.get()) > 1
}
