//! What the provider says a place refers to, as `find` answers it: each definition of the identifier
//! at the place. A workspace target keeps a named declaration when one can be projected from
//! its admitted file, otherwise its native range. Outside paths remain unread.

use code_contract::{Definition, EvidenceSource, Gap, Origin, WorkspacePath};
use lsp_types::Range;
use lsp_types::request::GotoDefinition;

use super::Provider;
use super::failure::Failure;
use crate::session::NoAnswer;
use crate::workspace::{Occurrence, is_in_package};

mod declared;
pub(super) use declared::{declared_in_outline, target_occurrence};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PlaceStart {
    Cancelled,
    Unsupported,
}

impl PlaceStart {
    fn answer(self, file: &WorkspacePath, at: &Occurrence, program: &str) -> Result<(Vec<Definition>, Vec<Gap>), Failure> {
        match self {
            Self::Cancelled => Err(Failure::Cancelled),
            Self::Unsupported => Ok((
                Vec::new(),
                vec![no_definition(
                    file,
                    at,
                    format!("{program} did not advertise definition lookup"),
                )],
            )),
        }
    }
}

fn place_start(stopped: bool, offers_definition: bool) -> Option<PlaceStart> {
    [
        stopped.then_some(PlaceStart::Cancelled),
        (!offers_definition).then_some(PlaceStart::Unsupported),
    ]
    .into_iter()
    .flatten()
    .next()
}

impl Provider {
    /// The definitions of the identifier at `at` in `file`, whose text `text` holds, with the gaps of
    /// the answer. The server is given the file first, so it judges the bytes that Code Belt read. A
    /// place with no definition is a gap: an answer that shows nothing is not an empty answer.
    pub(crate) fn definitions_at(
        &mut self,
        file: &WorkspacePath,
        text: &str,
        at: &Occurrence,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Vec<Definition>, Vec<Gap>), Failure> {
        if let Some(start) = place_start(stop(), self.capabilities.offers_definition()) {
            return start.answer(file, at, self.profile.name);
        }
        self.open(file, text, stop)?;
        let places = match self.navigate_named::<GotoDefinition>(file, at, stop) {
            Ok(places) => places,
            Err(NoAnswer::Stopped) => return Err(Failure::Cancelled),
            Err(NoAnswer::Failed(_, reason)) => {
                return Ok((Vec::new(), vec![no_definition(file, at, reason)]));
            }
        };
        let origin = Origin { source: EvidenceSource::LanguageProvider, program: self.info() };
        let mut gaps = Vec::new();
        let mut definitions: Vec<_> = places
            .into_iter()
            .filter_map(|(defined_in, range)| self.definition_of(defined_in, range, &origin, &mut gaps))
            .collect();
        definitions.sort_by_key(order);
        definitions.dedup();
        let no_answer = definitions.is_empty() && gaps.is_empty();
        gaps.extend(no_answer.then(|| {
            no_definition(
                file,
                at,
                "the provider gave no definition for this identifier".to_owned(),
            )
        }));
        Ok((definitions, gaps))
    }

    /// The definition that one place of the answer names: the declaration in a file of the
    /// workspace, or the path of a file outside it. Nothing, when Code Belt cannot name the declaration.
    fn definition_of(
        &self,
        defined_in: Result<WorkspacePath, String>,
        range: Range,
        origin: &Origin,
        gaps: &mut Vec<Gap>,
    ) -> Option<Definition> {
        let outside = |path: String| Definition::Outside { origin: origin.clone(), path };
        match defined_in {
            Ok(defined_in) if !is_in_package(&defined_in) => self.definition_in(&defined_in, range, origin, gaps),
            Ok(defined_in) => Some(outside(defined_in.as_str().to_owned())),
            Err(path) => Some(outside(path)),
        }
    }
}

/// The workspace file that a definition is in. `None` for a definition outside the workspace.
pub(crate) const fn definition_file(definition: &Definition) -> Option<&WorkspacePath> {
    match definition {
        Definition::Workspace { found, .. } => Some(found.declaration.span.file()),
        Definition::WorkspaceTarget { range, .. } => Some(range.file()),
        Definition::Outside { .. } => None,
    }
}

/// The gap of an occurrence that the provider did not answer.
fn no_definition(file: &WorkspacePath, at: &Occurrence, reason: String) -> Gap {
    crate::answer::no_verdict(file.clone(), vec![at.position], reason)
}

/// The order of the definitions: the declarations of the workspace first, each by file and
/// position, then the paths outside it.
fn order(definition: &Definition) -> (u8, String, u32, u32) {
    match definition {
        Definition::Workspace { found, .. } => {
            let span = &found.declaration.span;
            let start = span.start();
            (
                0,
                span.file().as_str().to_owned(),
                start.line.get(),
                start.column.get(),
            )
        }
        Definition::Outside { path, .. } => (1, path.clone(), 0, 0),
        Definition::WorkspaceTarget { range, .. } => (
            0,
            range.file().as_str().to_owned(),
            range.start().line.get(),
            range.start().column.get(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{PlaceStart, place_start};

    #[test]
    fn cancellation_precedes_an_unsupported_definition_request() {
        assert_eq!(place_start(true, false), Some(PlaceStart::Cancelled));
        assert_eq!(place_start(false, false), Some(PlaceStart::Unsupported));
        assert_eq!(place_start(false, true), None);
    }
}
