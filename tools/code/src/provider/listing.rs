//! The references of a name, as the language server lists them, and the occurrences that a
//! listed place adds to the search for the name.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::num::NonZeroU32;

use code_contract::{Gap, Position, WorkspacePath};
use lsp_types::request::References;
use lsp_types::{Location, PartialResultParams, Range, ReferenceContext, ReferenceParams, WorkDoneProgressParams};

use crate::syntax::PropertyBinding;
use crate::workspace::{self, Candidate, Occurrence};

use super::failure::{Failure, failed, replay_modified};
use super::text::{Lines, columns_at};
use super::{Language, Provider, Question};

/// Every place that the provider listed as a reference, by file. A place is the line and the
/// UTF-16 unit where it starts, both from 0, with the unit where it ends. Then the places in the
/// output of a Cargo build script, which is outside the workspace: `path:line`.
#[derive(Default)]
pub(super) struct Listed(
    pub(super) BTreeMap<WorkspacePath, BTreeMap<(u32, u32), u32>>,
    pub(super) BTreeSet<String>,
);

impl Listed {
    fn add(&mut self, file: WorkspacePath, range: Range) -> Result<(), Failure> {
        if range.start.line != range.end.line || range.end.character <= range.start.character {
            return Err(failed(format!(
                "the provider listed a place in {file} that is not a stretch of one line"
            )));
        }
        self.0.entry(file).or_default().insert(
            (range.start.line, range.start.character),
            range.end.character,
        );
        Ok(())
    }

    /// The gap of the target that names each place in the output of a build script. Such code is
    /// compiled with the package, so an answer that leaves it out would call a used symbol unused.
    pub(super) fn generated_uses(&self, question: &Question<'_>) -> Option<Gap> {
        let places: Vec<_> = self.1.iter().map(String::as_str).collect();
        (!places.is_empty()).then(|| {
            crate::answer::no_verdict(
                question.target_file.clone(),
                question.declarations.iter().map(|at| at.position).collect(),
                format!(
                    "code that a build script generated names it, at {}",
                    places.join(", ")
                ),
            )
        })
    }

    /// How many places the list holds.
    pub(super) fn len(&self) -> usize {
        self.0.values().map(BTreeMap::len).sum()
    }

    pub(super) fn holds(&self, file: &WorkspacePath, occurrence: &Occurrence) -> bool {
        self.0
            .get(file)
            .is_some_and(|places| places.contains_key(&occurrence.place()))
    }

    /// One confirmed reference decides existence. Keep the witness for the same
    /// reconciliation rule that decides a full reference answer.
    pub(super) fn first_use<'a>(&self, question: &Question<'a>) -> Option<(&'a WorkspacePath, &'a Occurrence)> {
        question.candidates.iter().find_map(|(file, candidate)| {
            let places = self.0.get(file)?;
            let found = candidate.occurrences.iter().find(|at| {
                !at.declares
                    && places.contains_key(&at.place())
                    && !(file == question.target_file
                        && question
                            .declarations
                            .iter()
                            .any(|decl| decl.place() == at.place()))
            })?;
            Some((file, found))
        })
    }
}

impl Provider {
    /// TypeScript may enumerate the type and value of one symbol separately. Follow an
    /// omitted declaration only if the compiler links it to the original declaration.
    /// A shared import appears once, and an unconfirmed declaration remains a gap.
    pub(super) fn list_target(&mut self, question: &Question<'_>) -> Result<Listed, Failure> {
        let (first, rest) = question
            .declarations
            .split_first()
            .ok_or_else(|| failed("the target has no declaration"))?;
        let (file, stop) = (question.target_file, question.stop);
        let mut listed = Listed::default();
        self.list(file, first, &mut listed, stop)?;
        if !self.serves(Language::TypeScript) || !listed.holds(file, first) {
            return Ok(listed);
        }
        for other in rest {
            if !listed.holds(file, other) && self.defines_together(file, first, other, stop)? {
                self.list(file, other, &mut listed, stop)?;
            }
        }
        Ok(listed)
    }

    fn defines_together(
        &mut self,
        file: &WorkspacePath,
        first: &Occurrence,
        other: &Occurrence,
        stop: &dyn Fn() -> bool,
    ) -> Result<bool, Failure> {
        let definitions = self.definitions(file, other, stop)?;
        Ok([first, other].iter().all(|at| {
            definitions
                .iter()
                .any(|(path, range)| path.as_ref() == Some(file) && (range.start.line, range.start.character) == at.place())
        }))
    }

    /// Expands a listed property into references through its local binding.
    pub(super) fn list_bindings(
        &mut self,
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        listed: &mut Listed,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        for (file, candidate) in candidates {
            for binding in &candidate.bindings {
                if let Some(local) = bound_local(file, candidate, binding, listed)? {
                    self.list(file, &local, listed, stop)?;
                }
            }
        }
        Ok(())
    }

    /// Asks for the references at one place, declarations included, and adds them to the list.
    pub(super) fn list(
        &mut self,
        file: &WorkspacePath,
        at: &Occurrence,
        listed: &mut Listed,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        if stop() {
            return Err(Failure::Cancelled);
        }
        let asked;
        let places = if let Some(places) = self.prefetched.get(&(file.clone(), at.place())) {
            places
        } else {
            let params = ReferenceParams {
                text_document_position: self.place(file, at)?,
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
                context: ReferenceContext { include_declaration: true },
            };
            asked = replay_modified(|| self.session.request::<References>(params.clone(), stop))?.unwrap_or_default();
            &asked
        };
        for location in places {
            self.list_place(location, listed)?;
        }
        Ok(())
    }

    /// Adds one listed place. A place outside the workspace is in code that Code Belt does not read,
    /// such as the stub of the standard library that an import binds; the limit of consumers outside
    /// the workspace covers it. The output of a build script is outside too, but it is code of the
    /// package.
    fn list_place(&self, location: &Location, listed: &mut Listed) -> Result<(), Failure> {
        if !super::uri::outside(&self.home, &location.uri) {
            return listed.add(self.file_of(&location.uri)?, location.range);
        }
        if super::uri::is_build_output(&location.uri) {
            let path = super::uri::outside_path(&location.uri);
            let line = location.range.start.line + 1;
            listed.1.insert(format!("{path}:{line}"));
        }
        Ok(())
    }
}

/// The local name that a binding of a listed property introduces: the property itself when
/// the binding is shorthand. `None`: the binding is of a property that the provider does not
/// list, such as one with the same name on another object, which is no use of the target.
fn bound_local(
    file: &WorkspacePath,
    candidate: &Candidate,
    binding: &PropertyBinding,
    listed: &Listed,
) -> Result<Option<Occurrence>, Failure> {
    let property = candidate
        .occurrences
        .iter()
        .find(|occurrence| occurrence.start_byte == binding.key)
        .filter(|property| listed.holds(file, property));
    let Some(property) = property else {
        return Ok(None);
    };
    if binding.start == binding.key {
        return Ok(Some(property.clone()));
    }
    workspace::occurrence_at(&candidate.text, binding.start, binding.end)
        .map(Some)
        .map_err(failed)
}

/// The occurrences that the provider listed and that the search for the name did not find: a
/// place that is spelled with a local name. All places of one line are read in one pass.
pub(super) fn listed_only(
    text: &str,
    places: &BTreeMap<(u32, u32), u32>,
    found: &[Occurrence],
) -> Result<Vec<Occurrence>, String> {
    let known: HashSet<(u32, u32)> = found.iter().map(Occurrence::place).collect();
    let missing: Vec<((u32, u32), u32)> = places
        .iter()
        .filter(|(start, _)| !known.contains(start))
        .map(|(start, end)| (*start, *end))
        .collect();
    if missing.is_empty() {
        return Ok(Vec::new());
    }
    let lines = Lines::of(text);
    let outside = || "the provider listed a place that is not in the file".to_owned();
    let mut occurrences = Vec::with_capacity(missing.len());
    for on_line in missing.chunk_by(|left, right| left.0.0 == right.0.0) {
        let [((number, _), _), ..] = *on_line else {
            continue;
        };
        let (line_start, line) = lines.line(number).ok_or_else(outside)?;
        let mut units: Vec<u32> = on_line
            .iter()
            .flat_map(|((_, start), end)| [*start, *end])
            .collect();
        units.sort_unstable();
        units.dedup();
        let columns = columns_at(line, &units).ok_or_else(outside)?;
        for ((_, start), end) in on_line {
            let (start_byte, column) = *columns.get(start).ok_or_else(outside)?;
            let (end_byte, end_column) = *columns.get(end).ok_or_else(outside)?;
            occurrences.push(Occurrence {
                start_byte: line_start + start_byte,
                end_byte: line_start + end_byte,
                position: Position {
                    line: NonZeroU32::new(number + 1).ok_or_else(outside)?,
                    column: NonZeroU32::new(column).ok_or_else(outside)?,
                },
                end_column: NonZeroU32::new(end_column).ok_or_else(outside)?,
                utf16_column: *start,
                line_text: workspace::printed_line(line, start_byte..end_byte)?,
                is_code: true,
                // The provider lists it under a local name: an import under another name, or a
                // binding that takes the target out of an object. Both are uses of the target.
                declares: false,
            });
        }
    }
    Ok(occurrences)
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
