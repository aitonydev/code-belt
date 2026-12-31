//! The component files of Vue, Astro and MDX, which name TypeScript declarations and which tsrs
//! does not read. The pinned TypeScript 6 server with their plugins holds them in its projects, so
//! a rename of a declaration that they use can edit them at their own places.

use std::collections::{BTreeMap, BTreeSet};

use code_contract::{Edit, Gap, WorkspacePath};

use crate::Code;
use crate::provider::components::{self, ComponentServer};
use crate::provider::{Failure, LOAD_BOUND, Language, Replacement, failed};
use crate::session::{Budget, SETTLEMENT, SessionEnd};
use crate::workspace::{self, Occurrence};

use super::angular::{holds_every, markup};
use super::{Ending, Selection, answer_failed};

type Edits = BTreeMap<WorkspacePath, Vec<Replacement>>;

impl Code {
    /// Completes a TypeScript rename with the edits the component server makes in component
    /// files, and drops the unread gap of each Vue or Astro file that its project holds. Any
    /// ending but a cancellation keeps every gap.
    pub(super) fn component_rename(
        &self,
        selection: &mut Selection<'_>,
        target: (&WorkspacePath, &Occurrence),
        new_name: &str,
        edits: &mut Edits,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        if !asks_components(selection) {
            return Ok(());
        }
        let (renamed, project) = match self.component_edits(selection, target, new_name, edits, stop) {
            Ok(answer) => answer,
            Err(Ending::Cancelled) => return Err(Ending::Cancelled),
            Err(_) => return Ok(()),
        };
        *edits = renamed;
        let (spelled, candidates) = (selection.spelled, &selection.candidates);
        selection.gaps.retain(|gap| {
            !matches!(gap, Gap::UnreadLanguage { file, .. }
            if components::reads_whole(file)
                && (project.contains(file) || edits.contains_key(file))
                && candidates.get(file).is_some_and(|read| {
                    edited_every_spelling(file, &read.text, spelled, edits.get(file).map_or(0, Vec::len))
                }))
        });
        Ok(())
    }

    /// The rename of the component server, when it holds every edit of tsrs, and the files of the
    /// target's project. The component files it may edit are read into the candidates first.
    fn component_edits(
        &self,
        selection: &mut Selection<'_>,
        (file, first): (&WorkspacePath, &Occurrence),
        new_name: &str,
        edits: &Edits,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Edits, BTreeSet<WorkspacePath>), Ending> {
        self.read_components(selection)?;
        let components: Vec<&WorkspacePath> = unread_components(selection).collect();
        let (renamed, project) = self.renamed_by_typescript_6(selection, (file, first), new_name, &components, stop)?;
        if !holds_every(&renamed, edits) {
            return Err(answer_failed(
                "the component server's edits do not hold every edit of tsrs".to_owned(),
            ));
        }
        Ok((renamed, project))
    }

    /// The rename of the TypeScript 6 server, and the files of the target's project.
    pub(super) fn renamed_by_typescript_6(
        &self,
        selection: &Selection<'_>,
        (file, first): (&WorkspacePath, &Occurrence),
        new_name: &str,
        components: &[&WorkspacePath],
        stop: &dyn Fn() -> bool,
    ) -> Result<(Edits, BTreeSet<WorkspacePath>), Ending> {
        let mut server = self.start_components(stop)?;
        let read = |edited: &WorkspacePath| {
            selection
                .candidates
                .get(edited)
                .map(|candidate| candidate.text.to_string())
                .ok_or_else(|| {
                    failed(format!(
                        "the component server edits {edited}, which the search did not read"
                    ))
                })
        };
        let at = lsp_types::Position { line: first.position.line.get() - 1, character: first.utf16_column };
        let answer = server
            .open(file, components, stop)
            .and_then(|()| server.rename((file, at), (selection.spelled, new_name), &read, stop))
            .and_then(|renamed| Ok((renamed, server.project_files(file, stop)?)));
        self.end_server(server, answer)
    }

    /// The edits of moving `from` to `to` in the `unread` component files, and the files of them
    /// that the server's project holds, which it read. A file outside the project, a server that
    /// fails or one that is not selected leaves every file unread and adds no edit; only a
    /// cancellation is an ending.
    pub(crate) fn component_move_edits(
        &self,
        paths: (&WorkspacePath, &WorkspacePath),
        unread: &[WorkspacePath],
        stop: &dyn Fn() -> bool,
    ) -> Result<(Vec<Edit>, BTreeSet<WorkspacePath>), Ending> {
        let components: Vec<&WorkspacePath> = unread
            .iter()
            .filter(|file| components::reads_whole(file))
            .collect();
        if components.is_empty() || !components::is_selected() {
            return Ok(Default::default());
        }
        match self.component_moves(paths, &components, stop) {
            Err(Ending::Cancelled) => Err(Ending::Cancelled),
            Err(_) => Ok(Default::default()),
            Ok((edits, project)) => {
                let read = components
                    .into_iter()
                    .filter(|file| project.contains(*file))
                    .cloned()
                    .collect();
                Ok((edits, read))
            }
        }
    }

    fn component_moves(
        &self,
        (from, to): (&WorkspacePath, &WorkspacePath),
        components: &[&WorkspacePath],
        stop: &dyn Fn() -> bool,
    ) -> Result<(Vec<Edit>, BTreeSet<WorkspacePath>), Ending> {
        let mut server = self.start_components(stop)?;
        let stem = std::path::Path::new(from.as_str())
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        let read = |file: &WorkspacePath| {
            workspace::text(&self.workspace, file).map_err(|reason| failed(format!("{file} was not read: {reason}")))
        };
        let answer = server
            .open(from, components, stop)
            .and_then(|()| server.move_edits((from, to), stem, &read, stop))
            .and_then(|moved| Ok((moved, server.project_files(from, stop)?)));
        let (moved, project) = self.end_server(server, answer)?;
        let mut edits: Vec<Edit> = moved
            .into_values()
            .flatten()
            .map(|Replacement { span, new_text }| Edit { span, new_text })
            .collect();
        edits.sort_by(|left, right| (left.span.file(), left.span.start()).cmp(&(right.span.file(), right.span.start())));
        Ok((edits, project))
    }

    pub(super) fn start_components(&self, stop: &dyn Fn() -> bool) -> Result<ComponentServer, Ending> {
        let budget = self.admit_provider_start(components::LANGUAGE_SERVER, LOAD_BOUND, stop)?;
        ComponentServer::start(&self.workspace, budget)
            .map_err(|failure| self.provider_start_failed(components::LANGUAGE_SERVER, failure, stop))
    }

    /// Ends the server and gives its answer, unless its owner is left pending: the server is then
    /// kept to be ended later, and the answer is lost.
    pub(super) fn end_server<T>(&self, server: ComponentServer, answer: Result<T, Failure>) -> Result<T, Ending> {
        if let SessionEnd::Pending(owner) = server.end(Budget::after(SETTLEMENT)) {
            let detail = owner.reason();
            self.servers.unsettled(&self.workspace, owner);
            return Err(answer_failed(detail));
        }
        Ok(answer?)
    }

    /// Reads the component files that spell the name, which the scan left unread.
    fn read_components(&self, selection: &mut Selection<'_>) -> Result<(), Ending> {
        let unread: Vec<WorkspacePath> = unread_components(selection).cloned().collect();
        for component in unread {
            let text = workspace::text(&self.workspace, &component)
                .map_err(|reason| code_contract::Refusal::TargetFileNotRead { file: component.clone(), reason })?;
            selection
                .candidates
                .entry(component)
                .or_insert_with(|| markup(text));
        }
        Ok(())
    }
}

/// Whether the edits of a component file reach every place that spells the name outside a string.
/// The server maps a use in a template through the generated code of its plugin, and a place that
/// the mapping misses is not edited: a file with a spelling left over stays unread, and the rename
/// names it. A quote in prose can hide a spelling from this count, which the project's own checker
/// still finds after the edits; it never adds a gap that the server's edits do not leave.
fn edited_every_spelling(file: &WorkspacePath, text: &str, name: &str, edited: usize) -> bool {
    let text = &*crate::syntax::spelling::code_of(std::path::Path::new(file.as_str()), text);
    let spelled = crate::syntax::spelling::words(text, name)
        .filter(|&at| outside_quotes(&text[text[..at].rfind('\n').map_or(0, |end| end + 1)..at]))
        .count();
    edited >= spelled
}

/// Whether no string is open at the end of `prefix`, a part of one line.
fn outside_quotes(prefix: &str) -> bool {
    prefix
        .chars()
        .fold(None::<char>, |open, c| match open {
            Some(quote) if c == quote => None,
            None if matches!(c, '"' | '\'' | '`') => Some(c),
            open => open,
        })
        .is_none()
}

/// Whether the component server can answer for this target: a TypeScript name that unread
/// component files spell, with the server selected.
fn asks_components(selection: &Selection<'_>) -> bool {
    selection.language == Language::TypeScript && unread_components(selection).next().is_some() && components::is_selected()
}

/// The component files that spell the name and that the scan left unread.
fn unread_components<'s>(selection: &'s Selection<'_>) -> impl Iterator<Item = &'s WorkspacePath> {
    selection.gaps.iter().filter_map(|gap| match gap {
        Gap::UnreadLanguage { file, .. } if components::is_component(file) => Some(file),
        _ => None,
    })
}

#[cfg(test)]
#[path = "components_tests.rs"]
mod tests;
