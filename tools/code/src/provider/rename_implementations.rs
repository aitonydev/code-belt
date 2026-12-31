//! A language server can rename calls through an override family but leave overriding declarations
//! behind: on a build such as commons-geometry, jdtls leaves a dozen with the old name, so the
//! project no longer compiles. Its answer to "where is this method implemented" names those
//! declarations, so a declaration it names that still spells the old name is renamed with the rest.
//!
//! In jdtls both answers come from its search index, which can miss a file while the server is busy
//! (on a loaded machine one run in three left `ConvexArea.getSize` or every call in one test file).
//! The definition of a name and the method a declaration overrides are read from the bindings of
//! the open file instead, so a name the rename missed is found from them: a use whose definition
//! is renamed, or a declaration whose overridden method is renamed, is renamed too, until no more
//! is found.

use std::collections::{BTreeMap, BTreeSet};

use code_contract::{EditRange, WorkspacePath};
use lsp_types::request::{GotoDefinition, GotoImplementation, Request};
use lsp_types::{Location, Position, Range, TextDocumentPositionParams};
use serde::{Deserialize, Serialize};

use crate::workspace::{Candidate, Occurrence};

use super::definitions::NamedPlace;
use super::failure::{Failure, failed};
use super::rename::{Edits, Replacement};
use super::text::{Lines, byte_range, edit_range_of};
use super::uri::outside_path;
use super::{Language, Provider};

/// jdtls's own request for the links of a place; `superImplementation` names the method that a
/// method declaration overrides, read from the type hierarchy of its class.
enum FindLinks {}

#[derive(Serialize, Deserialize)]
struct LinksOf {
    #[serde(rename = "type")]
    kind: String,
    position: TextDocumentPositionParams,
}

impl Request for FindLinks {
    type Params = LinksOf;
    type Result = Option<Vec<Location>>;
    const METHOD: &'static str = "java/findLinks";
}

impl Provider {
    /// The edits that rename the implementations of the declaration at `at` which the server's own
    /// rename left with the old name. None for a server whose rename covers its implementations.
    pub(super) fn left_with_the_old_name(
        &mut self,
        (file, at): (&WorkspacePath, &Occurrence),
        new_name: &str,
        (edits, candidates): (&Edits, &BTreeMap<WorkspacePath, Candidate>),
        stop: &dyn Fn() -> bool,
    ) -> Result<Edits, Failure> {
        if !(self.serves(Language::Java) || self.serves(Language::Python)) || !self.capabilities.offers_implementation() {
            return Ok(Edits::new());
        }
        let old = old_name(file, at, candidates)?;
        let places = self.navigate_named::<GotoImplementation>(file, at, stop)?;
        let added: Edits = spelling_files(places, candidates)
            .into_iter()
            .map(|(implemented, (text, ranges))| {
                let existing = edits.get(&implemented).map_or(&[][..], Vec::as_slice);
                let renames = unrenamed(&implemented, text, &ranges, existing, (old, new_name))?;
                Ok((implemented, renames))
            })
            .collect::<Result<_, Failure>>()?;
        let linked = self.links_of_unrenamed((edits, &added), candidates, stop)?;
        let names = [edits, &added]
            .into_iter()
            .flat_map(BTreeMap::values)
            .flatten()
            .filter(|edit| edit.new_text == new_name)
            .map(|edit| edit.span.clone())
            .collect();
        Ok(closed_over_links(added, names, linked, new_name))
    }

    /// Each occurrence of the old name in code that no edit covers, with the places that its
    /// definition, or the method it overrides, names in files that Code Belt read. A binding does not
    /// change while the edits grow, so each occurrence is asked about once.
    fn links_of_unrenamed(
        &mut self,
        planned: (&Edits, &Edits),
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Linked>, Failure> {
        let mut linked = Vec::new();
        for (file, at, span) in code_occurrences(candidates)? {
            if !covered(planned, &span) {
                let to = placed_spans(self.links(file, at, stop)?, candidates);
                linked.push((span, to));
            }
        }
        Ok(linked)
    }

    /// The definition of the name at `at` and, for a Java declaration, the method it overrides.
    fn links(&mut self, file: &WorkspacePath, at: &Occurrence, stop: &dyn Fn() -> bool) -> Result<Vec<NamedPlace>, Failure> {
        let mut places = self.navigate_named::<GotoDefinition>(file, at, stop)?;
        if at.declares && self.serves(Language::Java) {
            let position = self.place(file, at)?;
            let overridden = self
                .session
                .request::<FindLinks>(
                    LinksOf { kind: "superImplementation".to_owned(), position },
                    stop,
                )?
                .unwrap_or_default();
            places.extend(overridden.into_iter().map(|link| {
                (
                    self.file_of(&link.uri).map_err(|_| outside_path(&link.uri)),
                    link.range,
                )
            }));
        }
        Ok(places)
    }
}

/// An occurrence that no edit covers, with the places that its bindings name.
type Linked = (EditRange, Vec<EditRange>);

/// The added edits, extended until no occurrence links to a renamed name other than itself
/// without being renamed too. A use of a renamed declaration, and a declaration that overrides
/// a renamed method, are renamed; so in turn are the uses and overrides of those.
fn closed_over_links(mut added: Edits, mut names: BTreeSet<EditRange>, mut linked: Vec<Linked>, new_name: &str) -> Edits {
    loop {
        let (found, rest): (Vec<Linked>, Vec<Linked>) = linked.into_iter().partition(|(span, to)| {
            to.iter()
                .any(|place| place != span && names.contains(place))
        });
        if found.is_empty() {
            added.retain(|_, renames| !renames.is_empty());
            return added;
        }
        for (span, _) in found {
            names.insert(span.clone());
            let renames = added.entry(span.file().clone()).or_default();
            renames.push(Replacement { span, new_text: new_name.to_owned() });
        }
        linked = rest;
    }
}

/// Whether an edit of the plan covers the place, whatever it writes there.
fn covered((edits, added): (&Edits, &Edits), place: &EditRange) -> bool {
    [edits, added]
        .into_iter()
        .flat_map(|edits| edits.get(place.file()).into_iter().flatten())
        .any(|edit| edit.span.start() <= place.start() && place.end() <= edit.span.end())
}

/// Each occurrence in code of the files that Code Belt read, with the span it covers.
pub(super) fn code_occurrences(
    candidates: &BTreeMap<WorkspacePath, Candidate>,
) -> Result<Vec<(&WorkspacePath, &Occurrence, EditRange)>, Failure> {
    candidates
        .iter()
        .flat_map(|(file, read)| {
            let lines = Lines::of(&read.text);
            read.occurrences
                .iter()
                .filter(|at| at.is_code)
                .map(move |at| {
                    edit_range_of(file, &lines, range_of(at, &read.text))
                        .map(|span| (file, at, span))
                        .ok_or_else(|| failed("an occurrence has invalid source positions"))
                })
        })
        .collect()
}

/// The range that an occurrence covers, as a language server counts it.
pub(super) fn range_of(at: &Occurrence, text: &str) -> Range {
    let (line, start) = at.place();
    let units = text
        .get(at.start_byte..at.end_byte)
        .map_or(0, |name| name.encode_utf16().count());
    let end = start + u32::try_from(units).unwrap_or(0);
    Range::new(Position::new(line, start), Position::new(line, end))
}

/// The places in files that Code Belt read, each with its span there.
fn placed_spans(places: Vec<NamedPlace>, candidates: &BTreeMap<WorkspacePath, Candidate>) -> Vec<EditRange> {
    places
        .into_iter()
        .filter_map(|(file, range)| {
            let file = file.ok()?;
            edit_range_of(&file, &Lines::of(&candidates.get(&file)?.text), range)
        })
        .collect()
}

/// The places that the server names in files that Code Belt read, by file, with the text Code Belt read. A file that Code Belt did not
/// read does not spell the old name, as a class that implements an interface does not spell it
/// where it implements a subtype, so no place of it can still hold the old name.
fn spelling_files(
    places: Vec<NamedPlace>,
    candidates: &BTreeMap<WorkspacePath, Candidate>,
) -> BTreeMap<WorkspacePath, (&str, Vec<Range>)> {
    let mut ranges: BTreeMap<WorkspacePath, (&str, Vec<Range>)> = BTreeMap::new();
    for (file, range) in places {
        if let Ok(file) = file
            && let Some(read) = candidates.get(&file)
        {
            ranges
                .entry(file)
                .or_insert_with(|| (&read.text, Vec::new()))
                .1
                .push(range);
        }
    }
    ranges
}

/// The name that the declaration at `at` spells in its file.
pub(super) fn old_name<'c>(
    file: &WorkspacePath,
    at: &Occurrence,
    candidates: &'c BTreeMap<WorkspacePath, Candidate>,
) -> Result<&'c str, Failure> {
    candidates
        .get(file)
        .and_then(|own| own.text.get(at.start_byte..at.end_byte))
        .ok_or_else(|| failed("the renamed name lies outside the source snapshot of its file"))
}

/// The edits that give `new` to each range of `text` that still spells `old` and lies in no edit
/// of `existing`.
fn unrenamed(
    file: &WorkspacePath,
    text: &str,
    ranges: &[Range],
    existing: &[Replacement],
    (old, new): (&str, &str),
) -> Result<Vec<Replacement>, Failure> {
    let lines = Lines::of(text);
    let mut renames = Vec::new();
    for range in ranges {
        let bytes = byte_range(&lines, *range).ok_or_else(|| failed("an implementation has invalid source positions"))?;
        if text.get(bytes) != Some(old) {
            continue;
        }
        let span =
            edit_range_of(file, &lines, *range).ok_or_else(|| failed("an implementation has invalid source positions"))?;
        let covered = existing
            .iter()
            .any(|edit| edit.span.start() <= span.start() && span.end() <= edit.span.end());
        if !covered {
            renames.push(Replacement { span, new_text: new.to_owned() });
        }
    }
    Ok(renames)
}

#[cfg(test)]
#[path = "rename_implementations_tests.rs"]
mod tests;
