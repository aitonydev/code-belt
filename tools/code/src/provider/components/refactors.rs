//! The refactorings of the TypeScript 6 server: extracting a function or a constant, and the
//! rewrites of a selection. tsrs offers none of them.

use code_contract::{ChangeRefusal, WorkspacePath};
use lsp_types::Range;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Changed, ComponentServer, Edits, Read, by_file, placed};
use crate::provider::actions::declined;
use crate::provider::failure::{Failure, failed};
use crate::provider::indent;

/// What the name of every refactoring starts with, which tells it from an action of tsrs.
pub(crate) const PREFIX: &str = "tsserver-";

/// One refactoring that the server offers for a selection.
pub(crate) struct Refactoring {
    group: String,
    action: String,
    pub(crate) title: String,
    pub(crate) kind: Option<String>,
}

impl Refactoring {
    /// Its name, which holds no space and stays the same while the server offers it.
    pub(crate) fn name(&self) -> String {
        format!("{PREFIX}{}-{}", self.group, self.action)
            .to_lowercase()
            .replace(' ', "-")
    }
}

#[derive(Deserialize)]
struct Group {
    name: String,
    actions: Vec<Offered>,
}

#[derive(Deserialize)]
struct Offered {
    name: String,
    description: String,
    kind: Option<String>,
}

impl ComponentServer {
    /// Opens a file whose edits are to keep its indentation.
    pub(crate) fn open_to_edit(&mut self, file: &WorkspacePath, text: &str, stop: &dyn Fn() -> bool) -> Result<(), Failure> {
        self.open(file, &[], stop)?;
        let options = json!({ "formatOptions": indent::of(text).format_options() });
        self.ask("configure", &options, stop).map(drop)
    }

    /// The refactorings of a selection that edit files in place. One that moves code to another
    /// file is left out: the server asks its editor for that file.
    pub(crate) fn refactorings(
        &mut self,
        file: &WorkspacePath,
        range: Range,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Refactoring>, Failure> {
        let asked = self.selection(file, range, [("triggerReason", "invoked")]);
        let body = self
            .ask("getApplicableRefactors", &asked, stop)?
            .unwrap_or_else(|| Value::Array(Vec::new()));
        let groups: Vec<Group> = serde_json::from_value(body).map_err(|error| failed(error.to_string()))?;
        Ok(groups
            .into_iter()
            .flat_map(|Group { name, actions }| {
                actions.into_iter().map(move |offered| Refactoring {
                    group: name.clone(),
                    action: offered.name,
                    title: offered.description,
                    kind: offered.kind,
                })
            })
            .filter(|offered| {
                offered
                    .kind
                    .as_deref()
                    .is_none_or(|kind| !kind.starts_with("refactor.move"))
            })
            .collect())
    }

    /// The edits of the refactoring named `name`, placed in the texts that `read` gives.
    pub(crate) fn refactor(
        &mut self,
        (file, range): (&WorkspacePath, Range),
        name: &str,
        read: Read<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Edits, Failure> {
        #[derive(Deserialize)]
        struct Body {
            edits: Vec<Changed>,
        }
        let chosen = self
            .refactorings(file, range, stop)?
            .into_iter()
            .find(|offered| offered.name() == name)
            .ok_or_else(|| declined(ChangeRefusal::ActionNotOffered { name: name.to_owned() }))?;
        let action = [
            ("refactor", chosen.group.as_str()),
            ("action", &chosen.action),
        ];
        let asked = self.selection(file, range, action);
        let body = self
            .ask("getEditsForRefactor", &asked, stop)?
            .ok_or_else(|| failed(format!("the TypeScript server gave no edits for {name}")))?;
        let body: Body = serde_json::from_value(body).map_err(|error| failed(error.to_string()))?;
        placed(&self.root, by_file(body.edits), read, &|_, _| true)
    }

    /// The arguments that name a selection, which the server counts from 1, and `more` of them.
    fn selection<const N: usize>(&self, file: &WorkspacePath, range: Range, more: [(&str, &str); N]) -> Value {
        let places = [
            ("startLine", range.start.line),
            ("startOffset", range.start.character),
            ("endLine", range.end.line),
            ("endOffset", range.end.character),
        ];
        places
            .map(|(name, at)| (name.to_owned(), json!(at + 1)))
            .into_iter()
            .chain(more.map(|(name, value)| (name.to_owned(), json!(value))))
            .chain([("file".to_owned(), json!(self.root.join(file.as_str())))])
            .collect()
    }
}
