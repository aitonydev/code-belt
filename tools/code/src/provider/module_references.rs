use std::collections::BTreeSet;

use code_contract::{Span, WorkspacePath};
use lsp_types::{DocumentSymbol, Range};

use super::Provider;
use super::failure::{Failure, failed};
use super::listing::Listed;
use super::text::{Lines, byte_range, span_of};
use crate::workspace::{Occurrence, Sources, occurrence_at};

impl Provider {
    pub(crate) fn module_references(
        &mut self,
        files: &BTreeSet<WorkspacePath>,
        declarations: Vec<(&WorkspacePath, Occurrence)>,
        sources: &Sources,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Span>, Failure> {
        let mut listed = Listed::default();
        for file in files {
            let text = source(sources, file)?;
            let symbols = self.symbols_in(file, text, stop)?;
            let lines = Lines::of(text);
            for range in selections(&symbols) {
                let bytes =
                    byte_range(&lines, range).ok_or_else(|| failed(format!("the declaration range in {file} was not read")))?;
                let at = occurrence_at(text, bytes.start, bytes.start).map_err(failed)?;
                self.list(file, &at, &mut listed, stop)?;
            }
        }
        for (parent, declaration) in declarations {
            self.open(parent, source(sources, parent)?, stop)?;
            let definitions = self.definitions(parent, &declaration, stop)?;
            if definitions
                .iter()
                .any(|(file, _)| file.as_ref().is_some_and(|file| files.contains(file)))
            {
                self.list(parent, &declaration, &mut listed, stop)?;
            }
        }
        spans(files, sources, listed)
    }
}

fn source<'a>(sources: &'a Sources, file: &WorkspacePath) -> Result<&'a str, Failure> {
    sources
        .get(file)
        .map(|(_, text)| text.as_str())
        .ok_or_else(|| failed(format!("{file} was not read")))
}

fn selections(symbols: &[DocumentSymbol]) -> Box<dyn Iterator<Item = Range> + '_> {
    Box::new(symbols.iter().flat_map(|symbol| {
        std::iter::once(symbol.selection_range).chain(selections(symbol.children.as_deref().unwrap_or_default()))
    }))
}

fn spans(seeds: &BTreeSet<WorkspacePath>, sources: &Sources, listed: Listed) -> Result<Vec<Span>, Failure> {
    listed
        .0
        .into_iter()
        .filter(|(file, _)| !seeds.contains(file))
        .map(|(file, places)| {
            let text = source(sources, &file)?;
            let (&(line, character), &end) = places.first_key_value().ok_or_else(|| {
                failed(format!(
                    "the provider supplied an empty set of references in {file}"
                ))
            })?;
            let range = Range::new(
                lsp_types::Position::new(line, character),
                lsp_types::Position::new(line, end),
            );
            span_of(&file, &Lines::of(text), range).ok_or_else(|| failed(format!("the reference range in {file} was not read")))
        })
        .collect()
}
