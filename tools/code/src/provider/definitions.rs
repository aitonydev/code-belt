//! The definitions that the language server gives for an occurrence that the listing did not
//! hold, and the navigation that asks for them.

use std::collections::{BTreeMap, HashMap};

use code_contract::WorkspacePath;
use lsp_types::request::{GotoDefinition, Request};
use lsp_types::{GotoDefinitionParams, GotoDefinitionResponse, Range, Uri};

use crate::answer::{Definition, Examined, Said};
use crate::session::{FailureKind, NoAnswer};
use crate::workspace::{Candidate, Occurrence};

use super::Provider;
use super::failure::{Failure, failed, replay_modified};
use super::listing::{Listed, listed_only};
use super::text::{Lines, span_of};
use super::uri::outside_path;

/// Raw syntax changes a token's spelling without creating a local alias.
pub(super) fn alias(file: &WorkspacePath, candidate: &Candidate, at: &Occurrence, name: &str) -> Option<String> {
    fn bare(word: &str) -> &str {
        word.strip_prefix("r#").unwrap_or(word)
    }
    let spelled = &candidate.text[at.start_byte..at.end_byte];
    if super::Language::of(std::path::Path::new(file.as_str())) == Some(super::Language::Rust) {
        return (bare(spelled) != bare(name)).then(|| spelled.to_owned());
    }
    // A script may spell its original name with escapes.
    if spelled == name
        || candidate
            .occurrences
            .binary_search_by_key(&at.start_byte, |site| site.start_byte)
            .is_ok()
    {
        return None;
    }
    Some(spelled.to_owned())
}

/// Why no place of a file has a verdict when its lines have other numbers to the server.
const LONE_RETURN: &str = "the file holds a carriage return without a line feed, which the server counts as the end \
of a line, so the lines that it names are others: write the file with one kind of line end";

fn holds_a_lone_return(text: &str) -> bool {
    text.match_indices('\r')
        .any(|(at, _)| text.as_bytes().get(at + 1) != Some(&b'\n'))
}

/// A place that the provider gives: the file that holds it, which is a file of the workspace or the
/// path of one outside it, and the range of the place in that file.
pub(super) type NamedPlace = (Result<WorkspacePath, String>, Range);

/// One file of the question, with the places that the provider listed in it.
#[derive(Clone, Copy)]
struct Held<'a> {
    file: &'a WorkspacePath,
    candidate: &'a Candidate,
    places: Option<&'a BTreeMap<(u32, u32), u32>>,
}

impl Provider {
    /// Opening another entry point can move an unchanged file to a different tsconfig.
    pub(super) fn documents_changed(&mut self) {
        if self.serves(super::Language::TypeScript) {
            self.defined.clear();
        }
    }

    /// Asks for definitions of every unlisted occurrence, retaining source spans.
    pub(super) fn examine(
        &mut self,
        name: &str,
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        joined: &BTreeMap<WorkspacePath, Candidate>,
        listed: &Listed,
        stop: &dyn Fn() -> bool,
    ) -> Result<BTreeMap<WorkspacePath, Vec<Examined>>, Failure> {
        if !self.serves(super::Language::Rust) && !self.serves(super::Language::TypeScript) {
            self.defined.clear();
        }
        let unlisted: Vec<_> = candidates
            .iter()
            .chain(joined)
            .flat_map(|(file, read)| read.occurrences.iter().map(move |at| (file, at)))
            .filter(|(file, at)| !listed.holds(file, at))
            .collect();
        self.definitions_ahead(&unlisted, stop)?;
        let mut lines: HashMap<&WorkspacePath, Lines<'_>> = HashMap::new();
        let mut examined = BTreeMap::new();
        for (file, candidate) in candidates.iter().chain(joined) {
            let held = Held { file, candidate, places: listed.0.get(file) };
            let held = self.examine_file(name, held, (candidates, joined), &mut lines, stop)?;
            examined.insert(file.clone(), held);
        }
        Ok(examined)
    }

    /// Every occurrence of one file: the listed ones, and the definitions of the others.
    fn examine_file<'a>(
        &mut self,
        name: &str,
        held: Held<'a>,
        (candidates, joined): (
            &'a BTreeMap<WorkspacePath, Candidate>,
            &'a BTreeMap<WorkspacePath, Candidate>,
        ),
        lines: &mut HashMap<&'a WorkspacePath, Lines<'a>>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Examined>, Failure> {
        let Held { file, candidate, places } = held;
        if holds_a_lone_return(&candidate.text) {
            return Ok(candidate
                .occurrences
                .iter()
                .map(|at| Examined { occurrence: at.clone(), alias: None, said: Said::Failed(LONE_RETURN.to_owned()) })
                .collect());
        }
        let unresolved = self.unresolved_imports(file, candidate, stop)?;
        let listed_only = match places {
            Some(places) => listed_only(&candidate.text, places, &candidate.occurrences)
                .map_err(|reason| failed(format!("{file}: {reason}")))?,
            None => Vec::new(),
        };
        candidate
            .occurrences
            .iter()
            .cloned()
            .chain(listed_only)
            .chain(unresolved.star_occurrences().iter().cloned())
            .map(|occurrence| {
                let said = if let Some(specifier) = unresolved.specifier_at(occurrence.place()) {
                    Said::UnresolvedImport(specifier.to_owned())
                } else if places.is_some_and(|places| places.contains_key(&occurrence.place())) {
                    Said::Listed
                } else {
                    match self.definitions(file, &occurrence, stop) {
                        Ok(definitions) => unresolved.judge(
                            file,
                            definitions
                                .into_iter()
                                .map(|(defined_in, range)| definition_of(defined_in, range, candidates, joined, lines))
                                .collect(),
                        ),
                        Err(NoAnswer::Stopped) => return Err(Failure::Cancelled),
                        Err(NoAnswer::Failed(_, reason)) => Said::Failed(reason),
                    }
                };
                Ok(Examined { alias: alias(file, candidate, &occurrence, name), occurrence, said })
            })
            .collect()
    }

    /// Where the provider says an occurrence is defined: each place with its file, when that
    /// file is inside the workspace.
    pub(super) fn definitions(
        &mut self,
        file: &WorkspacePath,
        at: &Occurrence,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<(Option<WorkspacePath>, Range)>, NoAnswer> {
        self.navigate::<GotoDefinition>(file, at, stop)
    }

    /// Whether the provider says that a place is where its own name is defined.
    pub(crate) fn defines_itself(
        &mut self,
        file: &WorkspacePath,
        at: &Occurrence,
        stop: &dyn Fn() -> bool,
    ) -> Result<bool, Failure> {
        let definitions = self.definitions(file, at, stop)?;
        Ok(definitions
            .iter()
            .any(|(path, range)| path.as_ref() == Some(file) && (range.start.line, range.start.character) == at.place()))
    }

    pub(super) fn navigate<R>(
        &mut self,
        file: &WorkspacePath,
        at: &Occurrence,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<(Option<WorkspacePath>, Range)>, NoAnswer>
    where
        R: Request<Params = GotoDefinitionParams, Result = Option<GotoDefinitionResponse>>,
    {
        Ok(self
            .navigate_named::<R>(file, at, stop)?
            .into_iter()
            .map(|(defined_in, range)| (defined_in.ok(), range))
            .collect())
    }

    /// The places that the request gives, each with its file: a file of the workspace, or the path
    /// of a file outside it. The request is sent once; `navigate` only drops the paths.
    pub(super) fn navigate_named<R>(
        &mut self,
        file: &WorkspacePath,
        at: &Occurrence,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<NamedPlace>, NoAnswer>
    where
        R: Request<Params = GotoDefinitionParams, Result = Option<GotoDefinitionResponse>>,
    {
        if stop() {
            return Err(NoAnswer::Stopped);
        }
        let definition = R::METHOD == GotoDefinition::METHOD;
        let key = (file.clone(), at.place());
        let answer = if let Some(reply) = definition.then(|| self.defined.get(&key)).flatten() {
            reply.clone()
        } else {
            let params = self.definition_params(file, at).map_err(|_| {
                NoAnswer::Failed(
                    FailureKind::Permanent,
                    "the place of the occurrence has no URI".to_owned(),
                )
            })?;
            let reply = replay_modified(|| self.session.request::<R>(params.clone(), stop))?;
            if definition && self.serves(super::Language::TypeScript) && self.defined.len() < super::prefetch::REUSE_PLACES {
                self.defined.insert(key, reply.clone());
            }
            reply
        };
        Ok(answer
            .map_or_else(Vec::new, places_of)
            .into_iter()
            .map(|(uri, range)| (self.file_of(&uri).map_err(|_| outside_path(&uri)), range))
            .collect())
    }
}

/// The places of an answer, whichever of its three forms the provider used.
fn places_of(answer: GotoDefinitionResponse) -> Vec<(Uri, Range)> {
    match answer {
        GotoDefinitionResponse::Scalar(location) => vec![(location.uri, location.range)],
        GotoDefinitionResponse::Array(locations) => locations
            .into_iter()
            .map(|location| (location.uri, location.range))
            .collect(),
        GotoDefinitionResponse::Link(links) => links
            .into_iter()
            .map(|link| (link.target_uri, link.target_selection_range))
            .collect(),
    }
}

/// Resolves one provider definition against the source snapshots held by this question.
pub(super) fn definition_of<'a>(
    defined_in: Option<WorkspacePath>,
    range: Range,
    candidates: &'a BTreeMap<WorkspacePath, Candidate>,
    joined: &'a BTreeMap<WorkspacePath, Candidate>,
    lines: &mut HashMap<&'a WorkspacePath, Lines<'a>>,
) -> Definition {
    let span = defined_in.as_ref().and_then(|defined_in| {
        let (held, text) = candidates
            .get_key_value(defined_in)
            .or_else(|| joined.get_key_value(defined_in))?;
        let lines = lines.entry(held).or_insert_with(|| Lines::of(&text.text));
        span_of(defined_in, lines, range)
    });
    Definition { file: defined_in, place: (range.start.line, range.start.character), span }
}

#[cfg(test)]
#[path = "../../tests/process/internal/definitions.rs"]
mod process;
