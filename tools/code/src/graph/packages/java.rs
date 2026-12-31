//! Java names a type by the rules of its scope: the file's own types, then a single-type import, then
//! the types of its package, then those of an on-demand import, or by its full name anywhere.

use std::collections::{BTreeMap, BTreeSet};

use code_contract::WorkspacePath;

use super::super::Graph;
use super::{Links, declaring, link, unresolved};
use crate::question::Ending;
use crate::syntax;

type Types<'s, 'l> = BTreeMap<(&'l str, &'l str), Vec<&'s WorkspacePath>>;

pub(super) fn add(links: &Links<'_>, graph: &mut Graph) -> Result<(), Ending> {
    let types: Types<'_, '_> = declaring(links, |_, found, name| (found.package.as_str(), name));
    let packages: BTreeSet<&str> = types.keys().map(|(package, _)| *package).collect();
    for (text, found) in links.values() {
        let missing = found
            .imports
            .iter()
            .filter(|import| !import.wildcard && generated(&types, &packages, &import.path));
        for import in missing {
            unresolved(graph, text, &import.at, import.path.clone())?;
        }
        let imports = found
            .imports
            .iter()
            .map(|import| (&import.at, import.path.as_str()));
        let dotted = found.dotted.iter().map(|(name, at)| (at, name.as_str()));
        let full = imports
            .chain(dotted)
            .map(|(at, name)| (at, type_of(&types, name).cloned().unwrap_or_default()));
        let simple = found
            .names
            .iter()
            .map(|(name, at)| (at, in_scope(&types, found, name)));
        for (at, files) in full.chain(simple) {
            link(graph, text, at, files)?;
        }
    }
    Ok(())
}

/// Whether an imported type that no source declares is of a package that sources declare: a generator
/// writes it.
fn generated(types: &Types<'_, '_>, packages: &BTreeSet<&str>, path: &str) -> bool {
    let package = path.rsplit_once('.').map(|(package, _)| package);
    type_of(types, path).is_none() && package.is_some_and(|package| packages.contains(package))
}

/// The files that declare the type which a simple name means in a file.
fn in_scope<'s>(types: &Types<'s, '_>, found: &syntax::Links, name: &str) -> Vec<&'s WorkspacePath> {
    let imported = found.imports.iter().any(|import| {
        !import.wildcard
            && import
                .path
                .rsplit_once('.')
                .is_some_and(|(_, last)| last == name)
    });
    if imported || found.declares.iter().any(|own| own == name) {
        return Vec::new();
    }
    let on_demand = found
        .imports
        .iter()
        .filter(|import| import.wildcard)
        .map(|import| import.path.as_str());
    std::iter::once(found.package.as_str())
        .chain(on_demand)
        .find_map(|package| types.get(&(package, name)))
        .cloned()
        .unwrap_or_default()
}

/// The files that declare the type which a dotted name holds: the name itself, or the type that
/// a nested type or a member of it belongs to.
fn type_of<'t, 's>(types: &'t Types<'s, 't>, dotted: &'t str) -> Option<&'t Vec<&'s WorkspacePath>> {
    dotted
        .match_indices('.')
        .map(|(at, _)| at)
        .chain([dotted.len()])
        .filter_map(|end| dotted.get(..end)?.rsplit_once('.'))
        .find_map(|(package, name)| types.get(&(package, name)))
}
