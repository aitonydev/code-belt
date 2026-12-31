//! The entry points that Fallow reports, by file, with the source that keeps each one. `fallow dead-code`
//! does not say why it keeps a file. `fallow list --entry-points` names the source of each entry point,
//! and the owner of each file is read from its `package.json`. What those sources mean is `answer`'s.

#[cfg(test)]
#[path = "keep_tests.rs"]
mod tests;

use std::collections::BTreeMap;
use std::path::Path;

use code_contract::{Gap, Provider, WorkspacePath};

use super::exports::owner_of;
use crate::answer::Entry;
use crate::conventions::{name_of, unavailable};

/// The entry points of the workspace by file, from `fallow list --plugins --entry-points`. Fallow
/// writes the target of a `"."` export with a `./` segment, and that path is the same file.
pub(super) fn entries(
    program: &Path,
    root: &Path,
    stop: &dyn Fn() -> bool,
    provider: &Provider,
) -> Result<BTreeMap<WorkspacePath, Entry>, Vec<Gap>> {
    let stdout = crate::conventions::run::list(program, provider, root, stop).map_err(|reason| {
        vec![unavailable(
            &format!(
                "{} (its entry points could not be read: {reason})",
                name_of(provider)
            ),
            "fix the cause that the program names, then ask again".to_owned(),
        )]
    })?;
    let report = crate::conventions::report::parse(&stdout).map_err(|reason| {
        vec![unavailable(
            &format!("{} ({reason})", name_of(provider)),
            crate::conventions::program::INSTALL.to_owned(),
        )]
    })?;
    let mut entries: BTreeMap<WorkspacePath, Entry> = BTreeMap::new();
    for entry in report.entry_points {
        let file = entry.file(provider).map_err(|gap| vec![gap])?;
        let slot = entries
            .entry(file.clone())
            .or_insert_with(|| Entry { sources: Vec::new(), owner: owner_of(root, &file) });
        slot.sources.push(entry.source);
    }
    Ok(entries)
}
