//! The TypeScript server renames a declaration and keeps the name that its module offers:
//! `export { area }` becomes `export { size as area }`, and `module.exports = { area }` becomes
//! `{ area: size }`, so no importer is renamed. Its setting that writes the new name instead also
//! renames the property of every `{ area }` object, which no one asked for. A rename of a declaration
//! is a rename of what the module offers, so each such export is written as the new name, and each
//! place that takes the name from it is renamed in its own file.

use std::collections::{BTreeMap, HashSet};

use code_contract::{EditRange, WorkspacePath};

use crate::syntax::PropertyBinding;
use crate::workspace::{Candidate, Occurrence};

use super::failure::Failure;
use super::listing::Listed;
use super::rename::{Edits, Replacement};
use super::rename_implementations::code_occurrences;
use super::{Language, Provider};

type Candidates = BTreeMap<WorkspacePath, Candidate>;

/// One occurrence in code of the old name.
type Named<'c> = (&'c WorkspacePath, &'c Occurrence, EditRange);

impl Provider {
    /// Writes the new name in each export that the server's edits leave with the old one, and in what
    /// takes the name from it, until no export keeps the old name.
    pub(super) fn rename_through_exports(
        &mut self,
        edits: &mut Edits,
        new_name: &str,
        candidates: &Candidates,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        if !self.serves(Language::TypeScript)
            || edits
                .values()
                .flatten()
                .all(|edit| edit.new_text == new_name)
        {
            return Ok(());
        }
        let named = code_occurrences(candidates)?;
        while let Some(kept) = kept_export(edits, &named, new_name, candidates) {
            self.rename_one_export(kept, &named, edits, new_name, candidates, stop)?;
        }
        Ok(())
    }

    /// Writes the new name in one export, and in each place that the server says names it.
    fn rename_one_export(
        &mut self,
        (file, at, span): &Named<'_>,
        named: &[Named<'_>],
        edits: &mut Edits,
        new_name: &str,
        candidates: &Candidates,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        write_plainly(edits, span, new_name);
        let mut listed = Listed::default();
        self.list(file, at, &mut listed, stop)?;
        let binds = |(file, at, _): &&Named<'_>| {
            candidates
                .get(*file)
                .is_some_and(|read| binds_the_name_it_takes(read, at))
        };
        let (takers, rest): (Vec<_>, Vec<_>) = named
            .iter()
            .filter(|(file, at, _)| listed.holds(file, at))
            .partition(binds);
        for taker in takers {
            self.rename_what_takes(taker, edits, new_name, candidates, stop)?;
        }
        for (_, _, span) in rest {
            if !is_edited(edits, span) {
                write_plainly(edits, span, new_name);
            }
        }
        Ok(())
    }

    /// Renames a name that an import or a destructuring takes, with its uses in that file. A name
    /// that the file exports again keeps the server's text, which the next round finds.
    pub(super) fn rename_what_takes(
        &mut self,
        (file, at, span): &Named<'_>,
        edits: &mut Edits,
        new_name: &str,
        candidates: &Candidates,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        if !is_edited(edits, span) {
            let (more, _) = self.renamed_at(file, at, new_name, candidates, stop)?;
            for (file, more) in more {
                let known = edits.entry(file).or_default();
                let more: Vec<_> = more
                    .into_iter()
                    .filter(|edit| known.iter().all(|kept| kept.span != edit.span))
                    .collect();
                known.extend(more);
            }
        }
        if !exports(candidates, file).contains(&at.start_byte) {
            write_plainly(edits, span, new_name);
        }
        Ok(())
    }
}

/// The first export that the edits leave with the old name.
fn kept_export<'n, 'c>(
    edits: &Edits,
    named: &'n [Named<'c>],
    new_name: &str,
    candidates: &Candidates,
) -> Option<&'n Named<'c>> {
    named
        .iter()
        .filter(|(file, _, span)| {
            let of_file = edits.get(*file).into_iter().flatten();
            of_file
                .filter(|edit| edit.new_text != new_name)
                .any(|edit| edit.span == *span)
        })
        .find(|(file, at, _)| exports(candidates, file).contains(&at.start_byte))
}

fn exports(candidates: &Candidates, file: &WorkspacePath) -> HashSet<usize> {
    candidates.get(file).map_or_else(HashSet::new, |read| {
        crate::syntax::exports_under_own_name(&read.text, file)
    })
}

/// Whether the place takes a name from a module or an object and binds it unchanged, as
/// `import { area }`, `export { area } from` and `const { area } =` do.
pub(super) fn binds_the_name_it_takes(read: &Candidate, at: &Occurrence) -> bool {
    let start = at.start_byte;
    let imported = read.imports.iter().any(|import| import.names == [start; 2]);
    let destructured = |binding: &PropertyBinding| binding.key == start && binding.start == start;
    imported || read.bindings.iter().any(destructured)
}

fn is_edited(edits: &Edits, span: &EditRange) -> bool {
    edits
        .get(span.file())
        .into_iter()
        .flatten()
        .any(|edit| edit.span == *span)
}

/// Gives the place the new name and nothing else.
fn write_plainly(edits: &mut Edits, span: &EditRange, new_name: &str) {
    let of_file = edits.entry(span.file().clone()).or_default();
    of_file.retain(|edit| edit.span != *span);
    of_file.push(Replacement { span: span.clone(), new_text: new_name.to_owned() });
}
