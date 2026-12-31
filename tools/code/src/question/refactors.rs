//! The refactorings that `change list` and `change action` take from the TypeScript 6 server.

use std::collections::BTreeMap;

use code_contract::{ListedAction, Span, WorkspacePath};

use crate::provider::components::{self, ComponentServer};
use crate::provider::{Failure, Replacement, failed, range_of};
use crate::{Code, workspace};

use super::Ending;

type Edits = BTreeMap<WorkspacePath, Vec<Replacement>>;

impl Code {
    /// The refactorings offered by the selected TypeScript 6 server.
    pub(super) fn refactorings(&self, span: &Span, text: &str, stop: &dyn Fn() -> bool) -> Result<Vec<ListedAction>, Ending> {
        let range = range_of(text, span)?;
        let offered = self.ask_to_edit(span.file(), text, stop, |server| {
            server.refactorings(span.file(), range, stop)
        })?;
        Ok(offered
            .into_iter()
            .map(|offered| ListedAction {
                name: offered.name(),
                title: offered.title,
                kind: offered.kind,
                has_edit: true,
                has_command: false,
            })
            .collect())
    }

    /// The edits of one refactoring, and the server that made them.
    pub(super) fn refactoring_edits(
        &self,
        span: &Span,
        text: &str,
        name: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Edits, code_contract::Provider), Ending> {
        let range = range_of(text, span)?;
        let read = |file: &WorkspacePath| {
            workspace::text(&self.workspace, file).map_err(|reason| failed(format!("{file} was not read: {reason}")))
        };
        let edits = self.ask_to_edit(span.file(), text, stop, |server| {
            server.refactor((span.file(), range), name, &read, stop)
        })?;
        Ok((edits, components::identity()))
    }

    fn ask_to_edit<T>(
        &self,
        file: &WorkspacePath,
        text: &str,
        stop: &dyn Fn() -> bool,
        ask: impl FnOnce(&mut ComponentServer) -> Result<T, Failure>,
    ) -> Result<T, Ending> {
        let mut server = self.start_components(stop)?;
        let answer = server
            .open_to_edit(file, text, stop)
            .and_then(|()| ask(&mut server));
        self.end_server(server, answer)
    }
}
