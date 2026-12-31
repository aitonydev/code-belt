//! The module definitions behind imports of the name a reference question selects.

use std::collections::BTreeMap;

use code_contract::{Gap, Position, WorkspacePath};

use crate::answer::{Definition, Said};
use crate::syntax::NamedImport;
use crate::workspace::{Candidate, occurrence_at};

use super::Provider;
use super::failure::{Failure, failed};

#[derive(Default)]
pub(super) struct UnresolvedImports<'a> {
    specifiers: BTreeMap<(u32, u32), (&'a str, Position)>,
    stars: Vec<crate::workspace::Occurrence>,
}

impl<'a> UnresolvedImports<'a> {
    pub(super) fn specifier_at(&self, place: (u32, u32)) -> Option<&'a str> {
        self.specifiers.get(&place).map(|(specifier, _)| *specifier)
    }

    pub(super) fn star_occurrences(&self) -> &[crate::workspace::Occurrence] {
        &self.stars
    }

    fn add_import(&mut self, text: &str, import: &'a NamedImport) -> Result<(), String> {
        if import.star {
            let occurrence = occurrence_at(text, import.source, import.end)?;
            self.specifiers
                .insert(occurrence.place(), (&import.specifier, occurrence.position));
            self.stars.push(occurrence);
        } else {
            for name in import.names {
                let at = occurrence_at(text, name, name)?;
                self.specifiers
                    .insert(at.place(), (&import.specifier, at.position));
            }
        }
        Ok(())
    }

    pub(super) fn gaps(&self, file: &WorkspacePath) -> impl Iterator<Item = Gap> {
        let mut positions = BTreeMap::<&str, Vec<Position>>::new();
        for &(specifier, position) in self.specifiers.values() {
            positions.entry(specifier).or_default().push(position);
        }
        positions
            .into_iter()
            .map(|(specifier, at)| Gap::UnresolvedImport {
                file: file.clone(),
                at,
                specifier: ait_core::redact::redact(specifier).text().to_owned(),
            })
    }

    /// TypeScript can point an unresolved use back to its import binding.
    pub(super) fn judge(&self, file: &WorkspacePath, definitions: Vec<Definition>) -> Said {
        let specifier = definitions
            .iter()
            .filter(|definition| definition.file.as_ref() == Some(file))
            .find_map(|definition| self.specifier_at(definition.place));
        match specifier {
            Some(specifier) => Said::UnresolvedImport(specifier.to_owned()),
            None => Said::Defined(definitions),
        }
    }
}

impl Provider {
    pub(super) fn unresolved_imports<'a>(
        &mut self,
        file: &WorkspacePath,
        candidate: &'a Candidate,
        stop: &dyn Fn() -> bool,
    ) -> Result<UnresolvedImports<'a>, Failure> {
        let mut unresolved = UnresolvedImports::default();
        for import in &candidate.imports {
            let at = occurrence_at(&candidate.text, import.source, import.source).map_err(failed)?;
            if self.definitions(file, &at, stop)?.is_empty() {
                unresolved
                    .add_import(&candidate.text, import)
                    .map_err(failed)?;
            }
        }
        Ok(unresolved)
    }
}
