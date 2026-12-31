//! A Rust existence question can end on one independently resolved use.
//! Every other question, and every miss here, needs the reference listing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::WorkspacePath;
use lsp_types::{GotoDefinitionResponse, Range, Uri};

use super::{Evidence, Failure, Language, Named, Projection, Provider};
use crate::workspace::{Candidate, Hits, Occurrence, Scan};

const ROUNDS: usize = 1;
type Position = (u32, u32);
pub(super) type Proven = BTreeMap<WorkspacePath, BTreeSet<Position>>;

#[derive(Clone, Copy)]
struct Site<'a> {
    file: &'a WorkspacePath,
    candidate: &'a Candidate,
    at: &'a Occurrence,
}

struct Search<'a> {
    file: &'a WorkspacePath,
    place: Position,
    width: u32,
    choices: Vec<Site<'a>>,
}

impl Evidence {
    pub(crate) fn witnessed(&self, file: &WorkspacePath, place: Position) -> bool {
        self.proven
            .get(file)
            .is_some_and(|set| set.contains(&place))
    }

    pub(crate) fn find_uses(
        &mut self,
        provider: &mut Provider,
        projection: Projection,
        files: &[(&WorkspacePath, &String)],
        population: &[Vec<Named>],
        hits: &Hits,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        if projection != Projection::Existence || !provider.serves(Language::Rust) {
            return Ok(());
        }
        let mut pending = prepared(files, population, hits, stop)?;
        let mut tried = BTreeSet::new();
        for round in 0..ROUNDS {
            provider.try_sites(&pending, round, &mut tried, stop)?;
            pending.retain(|query| {
                if query.proven(provider, round) {
                    self.proven
                        .entry(query.file.clone())
                        .or_default()
                        .insert(query.place);
                    return false;
                }
                query.choices.len() > round + 1
            });
        }
        Ok(())
    }
}

fn prepared<'a>(
    files: &[(&'a WorkspacePath, &String)],
    population: &[Vec<Named>],
    hits: &'a Hits,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<Search<'a>>, Failure> {
    let mut pending = Vec::new();
    for (&(file, text), items) in files.iter().zip(population) {
        if stop() {
            return Err(Failure::Cancelled);
        }
        let bodies: BTreeMap<_, _> = crate::syntax::outline::kept(text, file).map_or_default(|outline| {
            outline
                .walk()
                .into_iter()
                .map(|(_, item)| (item.start, item.node))
                .collect()
        });
        for named in items {
            pending.extend(search(file, named, hits, &bodies)?);
        }
    }
    Ok(pending)
}

fn search<'a>(
    file: &'a WorkspacePath,
    named: &Named,
    hits: &'a Hits,
    bodies: &BTreeMap<usize, (usize, usize)>,
) -> Result<Option<Search<'a>>, Failure> {
    let Some(name) = named.name.last() else {
        return Ok(None);
    };
    let scan = hits.scan(name)?;
    let current = scan.candidates.get(file).and_then(|candidate| {
        candidate
            .occurrences
            .iter()
            .find(|at| at.place() == named.place)
    });
    let Some(body) = current.and_then(|at| bodies.get(&at.start_byte)) else {
        return Ok(None);
    };
    let width = u32::try_from(name.encode_utf16().count()).unwrap_or(u32::MAX);
    let choices = choices(scan, file, *body);
    Ok((!choices.is_empty()).then_some(Search { file, place: named.place, width, choices }))
}

/// Rank local uses by distance, then imports and other uses by directory.
/// Only the first few sites survive, regardless of the spelling's frequency.
fn choices<'a>(scan: &'a Scan, file: &WorkspacePath, (start, end): (usize, usize)) -> Vec<Site<'a>> {
    let mut selected = Vec::with_capacity(ROUNDS);
    if let Some((source, candidate)) = scan.candidates.get_key_value(file) {
        selected.extend(sites(source, candidate).filter(|site| !(start..end).contains(&site.at.start_byte)));
        selected.sort_by_key(|site| site.at.start_byte.abs_diff(start));
        selected.truncate(ROUNDS);
    }
    if selected.len() < ROUNDS {
        selected.extend(other_files(scan, file).take(ROUNDS - selected.len()));
    }
    selected
}

fn sites<'a>(file: &'a WorkspacePath, candidate: &'a Candidate) -> impl Iterator<Item = Site<'a>> {
    candidate
        .occurrences
        .iter()
        .filter(|at| at.is_code && !at.declares)
        .map(|at| Site { file, candidate, at })
}

fn other_files<'a>(scan: &'a Scan, file: &WorkspacePath) -> impl Iterator<Item = Site<'a>> + use<'a> {
    let here = Path::new(file.as_str()).parent();
    let mut files: Vec<_> = scan
        .candidates
        .iter()
        .filter(|(path, _)| *path != file)
        .collect();
    files.sort_by_key(|(path, _)| Path::new(path.as_str()).parent() != here);
    [true, false].into_iter().flat_map(move |import| {
        files
            .iter()
            .flat_map(|&(path, source)| sites(path, source))
            .filter(move |site| site.at.line_text.as_str().contains("use ") == import)
            .take(ROUNDS)
            .collect::<Vec<_>>()
    })
}

impl Provider {
    fn try_sites<'a>(
        &mut self,
        pending: &[Search<'a>],
        round: usize,
        tried: &mut BTreeSet<(&'a WorkspacePath, Position)>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        let mut places = Vec::new();
        for site in pending
            .iter()
            .filter_map(|search| search.choices.get(round))
        {
            if tried.insert((site.file, site.at.place())) {
                self.open_candidate(site.file, site.candidate, stop)?;
                places.push((site.file, site.at));
            }
        }
        self.definitions_ahead(&places, stop)
    }
}

impl Search<'_> {
    fn proven(&self, provider: &Provider, round: usize) -> bool {
        let Some(site) = self.choices.get(round) else {
            return false;
        };
        let answer = provider
            .defined
            .get(&(site.file.clone(), site.at.place()))
            .and_then(Option::as_ref);
        let Some((uri, range)) = answer.and_then(single) else {
            return false;
        };
        matches_target(
            self.file,
            self.place,
            self.width,
            provider.file_of(uri).ok().as_ref(),
            range,
        )
    }
}

const fn single(answer: &GotoDefinitionResponse) -> Option<(&Uri, Range)> {
    match answer {
        GotoDefinitionResponse::Scalar(location) => Some((&location.uri, location.range)),
        GotoDefinitionResponse::Array(locations) => {
            let [location] = locations.as_slice() else {
                return None;
            };
            Some((&location.uri, location.range))
        }
        GotoDefinitionResponse::Link(links) => {
            let [link] = links.as_slice() else {
                return None;
            };
            Some((&link.target_uri, link.target_selection_range))
        }
    }
}

fn matches_target(
    file: &WorkspacePath,
    (line, column): Position,
    width: u32,
    actual: Option<&WorkspacePath>,
    range: Range,
) -> bool {
    actual == Some(file)
        && range.start.line == line
        && range.start.character == column
        && range.end.line == line
        && column.checked_add(width) == Some(range.end.character)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::{Location, Position as At};

    fn fixture(text: &str) -> (WorkspacePath, Scan) {
        let file = WorkspacePath::parse("lib.rs").expect("path");
        let candidate = crate::workspace::examine(text.to_owned(), &file, "same").expect("source");
        (
            file.clone(),
            Scan { candidates: BTreeMap::from([(file, candidate)]), gaps: Vec::new(), names: BTreeSet::new() },
        )
    }

    #[test]
    fn a_recursive_call_alone_still_needs_the_reference_listing() {
        let text = "fn same() { same(); }";
        let (file, scan) = fixture(text);
        assert_eq!(scan.candidates[&file].occurrences.len(), 2);
        assert_eq!(choices(&scan, &file, (0, text.len())).len(), 0);
    }

    #[test]
    fn another_items_definition_cannot_replace_the_reference_listing() {
        let own = "fn same() {}";
        let (file, scan) = fixture(&format!("{own}\nfn caller() {{ other::same(); }}"));
        let found = choices(&scan, &file, (0, own.len()));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].at.place(), (1, 21));
        let other = WorkspacePath::parse("other.rs").expect("other file");
        let name = Range::new(At::new(0, 3), At::new(0, 7));
        assert!(!matches_target(&file, (0, 3), 4, Some(&other), name));
        assert!(!matches_target(&file, (2, 3), 4, Some(&file), name));
        assert!(matches_target(&file, (0, 3), 4, Some(&file), name));
        let location =
            Location { uri: crate::provider::uri::uri_of(Path::new("/workspace/lib.rs")).expect("file"), range: name };
        let ambiguous = GotoDefinitionResponse::Array(vec![location.clone(), location]);
        assert!(single(&ambiguous).is_none());
    }
}
