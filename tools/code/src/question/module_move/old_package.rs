//! The types of its old package that a moved Java file still names. They needed no import before the
//! move. jdtls 1.65.0 adds the import of some and leaves others: for `ConvexHull` of
//! commons-geometry it imports `Point`, a bound of a type parameter, and not `Region`, the type
//! that a method returns.

use std::path::Path;

use code_contract::WorkspacePath;

use super::super::Ending;
use super::super::folder_move::replacement;
use super::Edits;
use crate::change;
use crate::syntax::{Links, links_of};

/// Adds to the edits of the moved file `from` the imports that they leave out.
pub(super) fn import_the_rest(root: &Path, from: &WorkspacePath, text: &str, edits: &mut Edits) -> Result<(), Ending> {
    let Some(made) = edits.get_mut(from) else {
        return Ok(());
    };
    let after = change::edited_text(from, text, made)?;
    let (Some(old), Some(new)) = (links_of(text, from), links_of(&after, from)) else {
        return Ok(());
    };
    if old.package.is_empty() || old.package == new.package {
        return Ok(());
    }
    let folder = root.join(from.as_str());
    let is_beside = |name: &str| folder.with_file_name(format!("{name}.java")).is_file();
    let missing = unimported(&after, &new, is_beside);
    let Some(place) = place(&after, &new, &old.package).filter(|_| !missing.is_empty()) else {
        return Ok(());
    };
    let imports = missing
        .iter()
        .map(|name| format!("\nimport {}.{name};", old.package));
    let new_text = std::iter::once(place.gap.to_owned())
        .chain(imports)
        .collect();
    let added = replacement(from, &after, place.at..place.at, new_text)?;
    *made = change::compose(from, text, made, &[added])?;
    Ok(())
}

/// The names that the code spells on their own, that the file neither declares nor imports, and
/// that `is_beside` finds as a type of the old package.
fn unimported<'l>(text: &str, links: &'l Links, is_beside: impl Fn(&str) -> bool) -> Vec<&'l str> {
    let is_imported = |name: &str| {
        links
            .imports
            .iter()
            .any(|import| !import.wildcard && import.path.rsplit('.').next() == Some(name))
    };
    links
        .names
        .iter()
        .filter(|(_, at)| !text.get(..at.start).unwrap_or_default().ends_with('.'))
        .map(|(name, _)| name.as_str())
        .filter(|name| !links.declares.iter().any(|declared| declared == name) && !is_imported(name))
        .filter(|name| is_beside(name))
        .collect()
}

/// Where new imports go, and what stands before them.
#[derive(Debug, Eq, PartialEq)]
struct Place {
    at: usize,
    gap: &'static str,
}

/// After the last import of the old package, else after the last import, else after the package.
fn place(text: &str, links: &Links, package: &str) -> Option<Place> {
    let of_package = |path: &str| {
        path.rsplit_once('.')
            .is_some_and(|(before, _)| before == package)
    };
    let ended = |from: usize| Some(from + text.get(from..)?.find(';')? + 1);
    if let Some(import) = links
        .imports
        .iter()
        .rfind(|import| of_package(&import.path))
    {
        return Some(Place { at: ended(import.at.end)?, gap: "" });
    }
    let last = match links.imports.last() {
        Some(import) => import.at.end,
        None => links
            .names
            .get(links.package.split('.').next()?)
            .map(|at| at.end)?,
    };
    Some(Place { at: ended(last)?, gap: "\n" })
}

#[cfg(test)]
#[path = "old_package_tests.rs"]
mod tests;
