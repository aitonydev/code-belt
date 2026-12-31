use std::collections::BTreeMap;

use code_contract::{ChangeRefusal, Span, WorkspacePath};
use lsp_types::notification::DidChangeConfiguration;
use lsp_types::request::{CodeActionRequest, CodeActionResolveRequest};
use lsp_types::{
    CodeAction, CodeActionContext, CodeActionKind, CodeActionOrCommand, CodeActionParams, CodeActionTriggerKind,
    PartialResultParams, Range, WorkDoneProgressParams, WorkspaceEdit,
};

use crate::syntax::{Extraction, unextractable};
use crate::workspace;

use super::failure::{Failure, failed};
use super::rename::{Replacement, edits_by_uri, placed_in};
use super::text::{Lines, byte_range, position_at};
use super::{Provider, uri::outside_path};

/// The token that stands for the workspace root in an action's identity, so that one action has
/// one name in every copy of the workspace.
const ROOT: &str = "$WORKSPACE";

fn action_name(action: &CodeActionOrCommand, roots: &[&str]) -> Result<String, Failure> {
    let value = serde_json::to_value(action).map_err(|error| failed(error.to_string()))?;
    let stable = stable_json(&value, roots)?;
    let digest = blake3::hash(stable.as_bytes()).to_hex();
    Ok(format!(
        "lsp-{}",
        digest.chars().take(16).collect::<String>()
    ))
}

fn stable_json(value: &serde_json::Value, roots: &[&str]) -> Result<String, Failure> {
    match value {
        serde_json::Value::Object(object) => {
            let mut fields = object.iter().collect::<Vec<_>>();
            fields.sort_by_key(|(key, _)| *key);
            let fields = fields
                .into_iter()
                .map(|(key, value)| {
                    let key = serde_json::to_string(key).map_err(|error| failed(error.to_string()))?;
                    Ok(format!("{key}:{}", stable_json(value, roots)?))
                })
                .collect::<Result<Vec<_>, Failure>>()?
                .join(",");
            Ok(format!("{{{fields}}}"))
        }
        serde_json::Value::Array(items) => {
            let items = items
                .iter()
                .map(|item| stable_json(item, roots))
                .collect::<Result<Vec<_>, Failure>>()?
                .join(",");
            Ok(format!("[{items}]"))
        }
        serde_json::Value::String(text) => {
            let relative = roots
                .iter()
                .fold(text.clone(), |text, root| text.replace(root, ROOT));
            serde_json::to_string(&relative).map_err(|error| failed(error.to_string()))
        }
        value => serde_json::to_string(value).map_err(|error| failed(error.to_string())),
    }
}

impl Provider {
    /// The stable name of an action: the first 64 bits of the hash of the provider's response with the workspace root,
    /// as a URI and as a path, replaced by one token.
    pub(crate) fn action_name(&self, action: &CodeActionOrCommand) -> Result<String, Failure> {
        let uri = super::uri::uri_of(&self.home).map(|uri| uri.as_str().to_owned());
        let path = self.home.to_str().map(str::to_owned);
        let roots = [uri, path].into_iter().flatten().collect::<Vec<_>>();
        action_name(
            action,
            &roots.iter().map(String::as_str).collect::<Vec<_>>(),
        )
    }

    pub(crate) fn code_actions(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        range: Range,
        only: Option<Vec<CodeActionKind>>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<CodeActionOrCommand>, Failure> {
        if !self.capabilities.offers_code_actions() {
            return Ok(Vec::new());
        }
        if self.serves(super::Language::TypeScript) {
            // tsrs writes four spaces unless the editor's settings say what the file uses.
            let editor = super::indent::of(text).editor();
            self.session
                .notify::<DidChangeConfiguration>(lsp_types::DidChangeConfigurationParams { settings: editor })
                .map_err(failed)?;
        }
        let only = only.or_else(|| self.capabilities.code_action_kinds());
        let diagnostics = self.open_with_diagnostics(file, text, range, stop)?;
        self.session
            .request::<CodeActionRequest>(
                CodeActionParams {
                    text_document: lsp_types::TextDocumentIdentifier { uri: self.uri(file)? },
                    range,
                    context: CodeActionContext { diagnostics, only, trigger_kind: Some(CodeActionTriggerKind::INVOKED) },
                    work_done_progress_params: WorkDoneProgressParams::default(),
                    partial_result_params: PartialResultParams::default(),
                },
                stop,
            )
            .map(Option::unwrap_or_default)
            .map_err(Into::into)
    }

    pub(crate) fn edit_for_action(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        span: &Span,
        name: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<BTreeMap<WorkspacePath, Vec<Replacement>>, Failure> {
        let actions = self.code_actions(file, text, range_of(text, span)?, None, stop)?;
        let mut selected = None;
        for action in actions {
            if self.action_name(&action)? == name {
                selected = Some(action);
                break;
            }
        }
        let action = selected.ok_or_else(|| declined(ChangeRefusal::ActionNotOffered { name: name.to_owned() }))?;
        if self.serves(super::Language::Ruby) {
            kept_by_ruby_lsp(&action, text, span)?;
        }
        let edit = self.resolve_edit(action, stop)?;
        place_workspace_edit(self, edit)
    }

    pub(crate) fn edit_for_imports(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<BTreeMap<WorkspacePath, Vec<Replacement>>>, Failure> {
        let Some(edit) = self.organize_edit(file, text, stop)? else {
            return Ok(None);
        };
        place_workspace_edit(self, edit).map(Some)
    }

    /// The edits that organize the imports of `text`, which `file` would hold, placed in that text
    /// and not in the file on disk; none when the server finds nothing to do.
    pub(crate) fn organized_text(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Replacement>, Failure> {
        let Some(edit) = self.organize_edit(file, text, stop)? else {
            return Ok(Vec::new());
        };
        let mut placed = Vec::new();
        for (uri, edits) in edits_by_uri(edit)? {
            if self.file_of(&uri)? != *file {
                return Err(failed("organizing the imports of one file edited another"));
            }
            placed.extend(placed_in(file, text, edits)?);
        }
        Ok(placed)
    }

    fn organize_edit(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<WorkspaceEdit>, Failure> {
        let actions = self.code_actions(
            file,
            text,
            full_range(text),
            Some(vec![CodeActionKind::SOURCE_ORGANIZE_IMPORTS]),
            stop,
        )?;
        match actions.into_iter().find(is_organize_imports) {
            // jdtls offers the action on every file, and resolves it to no edit when the imports
            // are already in order.
            Some(action) => Ok(Some(self.resolved_edit(action, stop)?.unwrap_or_default())),
            None => Ok(None),
        }
    }

    fn resolve_edit(&mut self, response: CodeActionOrCommand, stop: &dyn Fn() -> bool) -> Result<WorkspaceEdit, Failure> {
        self.resolved_edit(response, stop)?
            .ok_or_else(|| failed("the provider did not resolve this action to a workspace edit"))
    }

    /// The edit of an action; none when the server resolves it to none.
    fn resolved_edit(
        &mut self,
        response: CodeActionOrCommand,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<WorkspaceEdit>, Failure> {
        let CodeActionOrCommand::CodeAction(mut action) = response else {
            return Err(failed(
                "the provider action is a command, not a workspace edit",
            ));
        };
        if action.edit.is_none() {
            action = self
                .session
                .request::<CodeActionResolveRequest>(action, stop)?;
        }
        if action.command.is_some() {
            return Err(failed("the provider action also requires a command"));
        }
        Ok(action.edit)
    }
}

/// Whether an action organizes imports. Kinds are hierarchical, so a server's own sub-kind
/// (`source.organizeImports.ts` of tsrs) is one too.
fn is_organize_imports(action: &CodeActionOrCommand) -> bool {
    let organize = CodeActionKind::SOURCE_ORGANIZE_IMPORTS;
    matches!(action, CodeActionOrCommand::CodeAction(CodeAction { kind: Some(kind), .. })
        if kind.as_str().strip_prefix(organize.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('.')))
}

pub(crate) fn range_of(text: &str, span: &Span) -> Result<Range, Failure> {
    let lines = Lines::of(text);
    let at = |place| position_at(&lines, place).ok_or_else(|| declined(ChangeRefusal::SpanOutsideText { span: span.clone() }));
    Ok(Range { start: at(span.start())?, end: at(span.end())? })
}

/// A change that the request itself rules out: the server did not fail.
pub(super) const fn declined(why: ChangeRefusal) -> Failure {
    Failure::Refused(crate::change::refused(why))
}

/// Refuses an extraction of ruby-lsp that would not keep what the code does.
fn kept_by_ruby_lsp(action: &CodeActionOrCommand, text: &str, span: &Span) -> Result<(), Failure> {
    let CodeActionOrCommand::CodeAction(action) = action else {
        return Ok(());
    };
    let Some(extraction) = Extraction::titled(&action.title) else {
        return Ok(());
    };
    let range = range_of(text, span)?;
    let why = byte_range(&Lines::of(text), range).and_then(|selected| unextractable(text, selected, extraction));
    why.map_or(Ok(()), |why| {
        let refusal = ChangeRefusal::ActionNotSafe { name: action.title.clone(), reason: why.to_string() };
        Err(declined(refusal))
    })
}

fn full_range(text: &str) -> Range {
    let lines = Lines::of(text);
    let line = u32::try_from(lines.line_count().saturating_sub(1)).unwrap_or(u32::MAX);
    let end = lines.line(line).map_or(0, |(_, text)| {
        u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
    });
    Range { start: lsp_types::Position { line: 0, character: 0 }, end: lsp_types::Position { line, character: end } }
}

fn place_workspace_edit(
    provider: &Provider,
    edit: WorkspaceEdit,
) -> Result<BTreeMap<WorkspacePath, Vec<Replacement>>, Failure> {
    let mut placed = BTreeMap::new();
    for (uri, edits) in edits_by_uri(edit)? {
        let file = provider.file_of(&uri)?;
        let text = workspace::text(&provider.root, &file).map_err(|reason| {
            failed(format!(
                "the provider edited {} which Code Belt cannot read: {reason}",
                outside_path(&uri)
            ))
        })?;
        let replacements = placed_in(&file, &text, edits)?;
        placed
            .entry(file)
            .or_insert_with(Vec::new)
            .extend(replacements);
    }
    Ok(placed)
}

#[cfg(test)]
mod tests {
    use code_contract::{ChangeRefusal, Position, Refusal, Span, WorkspacePath};
    use lsp_types::{CodeAction, CodeActionOrCommand, Command};
    use std::num::NonZeroU32;

    use super::{Failure, action_name, range_of};

    #[test]
    fn a_span_past_the_end_of_its_line_is_refused_as_the_request_and_not_the_server() {
        let at = |column| Position { line: NonZeroU32::MIN, column: NonZeroU32::new(column).expect("a column") };
        let file = WorkspacePath::parse("a.py").expect("a path inside the workspace");
        let span = Span::new(file, at(3), at(20)).expect("a span");
        let Err(Failure::Refused(Refusal::ChangeRefused { why: ChangeRefusal::SpanOutsideText { span: named } })) =
            range_of("value\n", &span)
        else {
            panic!("another ending");
        };
        assert_eq!(named, span);
        assert!(range_of("value = 1 # and a longer line\n", &span).is_ok());
    }

    fn named(action: &CodeActionOrCommand, roots: &[&str]) -> String {
        action_name(action, roots).unwrap_or_else(|_| panic!("a stable action name"))
    }

    fn extract_in(root: &str) -> CodeActionOrCommand {
        CodeActionOrCommand::CodeAction(CodeAction {
            title: "Extract function".to_owned(),
            command: Some(Command {
                title: "Extract function".to_owned(),
                command: "extract".to_owned(),
                arguments: Some(vec![
                    serde_json::json!({ "uri": format!("file://{root}/common/utils.go"), "path": format!("{root}/common/utils.go") }),
                ]),
            }),
            ..CodeAction::default()
        })
    }

    #[test]
    fn an_action_name_is_deterministic_for_the_provider_response() {
        let action = extract_in("/work/a");
        let first = named(&action, &["/work/a"]);
        assert_eq!(first, named(&action, &["/work/a"]));
        assert!(first.starts_with("lsp-"));
    }

    #[test]
    fn one_action_has_one_name_in_every_copy_of_the_workspace() {
        let here = named(&extract_in("/work/a"), &["file:///work/a", "/work/a"]);
        let there = named(
            &extract_in("/scratch/case-7"),
            &["file:///scratch/case-7", "/scratch/case-7"],
        );
        assert_eq!(here, there);
    }

    #[test]
    fn actions_on_different_files_keep_different_names() {
        let roots = ["file:///work/a", "/work/a"];
        assert_ne!(
            named(&extract_in("/work/a"), &roots),
            named(&extract_in("/work/a/sub"), &roots)
        );
    }

    #[test]
    fn a_sub_kind_of_organize_imports_organizes_imports() {
        let of_kind = |kind: &str| {
            CodeActionOrCommand::CodeAction(CodeAction { kind: Some(kind.to_owned().into()), ..CodeAction::default() })
        };
        for (kind, organizes) in [
            ("source.organizeImports", true),
            ("source.organizeImports.ts", true),
            ("source.organizeImportsLater", false),
            ("source.removeUnusedImports.ts", false),
            ("quickfix", false),
        ] {
            assert_eq!(
                super::is_organize_imports(&of_kind(kind)),
                organizes,
                "{kind}"
            );
        }
    }

    #[test]
    fn action_identity_ignores_object_key_order() {
        let first: serde_json::Value = serde_json::from_str(r#"{"z":1,"a":2}"#).expect("JSON");
        let second: serde_json::Value = serde_json::from_str(r#"{"a":2,"z":1}"#).expect("JSON");
        assert_eq!(
            super::stable_json(&first, &[]).unwrap_or_else(|_| panic!("canonical JSON")),
            super::stable_json(&second, &[]).unwrap_or_else(|_| panic!("canonical JSON"))
        );
    }
}
