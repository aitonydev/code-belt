//! Why Fallow keeps a file as used. `fallow dead-code` does not say, and `fallow list --entry-points`
//! names the source of each entry point. A file that Fallow keeps as a package's own entry is reached
//! from outside the workspace only through its package, so the package decides whether the workspace
//! can see every consumer.

#[cfg(test)]
#[path = "keep_tests.rs"]
mod tests;

use code_contract::{Limit, WorkspacePath};

use super::{DeadCode, Owner};

/// The sources of a package's own entry. `package.json exports` is the export map. `package.json main`
/// is the main field, and Fallow gives it also to the `"."` export. `package.json module` is the module
/// field, which the pinned Fallow names apart from `main`. `default index` is the entry that Fallow
/// takes when no package names one.
const PACKAGE_SOURCES: [&str; 4] = [
    "package.json exports",
    "package.json main",
    "package.json module",
    "default index",
];

/// What keeps a file as used, when a package's own entry is the reason.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Keep {
    /// The owning package is private, or no package owns the file. Every consumer is in the
    /// workspace, so the native verdict stands, and the limit names the reason.
    Private(Limit),
    /// The owning package may be published. A consumer outside the workspace may import the export,
    /// through this export of this package.
    Publishable { package: String, export: String },
}

impl DeadCode {
    /// What keeps the file as used, when it is a package's own entry and no other source keeps it.
    pub(super) fn keep_of(&self, file: &WorkspacePath) -> Option<Keep> {
        let entry = self.entries.get(file)?;
        keep(file, &entry.sources, entry.owner.as_ref()?)
    }
}

/// Decides what keeps a file, from the sources that Fallow gives it and the package that owns it.
/// `None`: a source is not a package's own entry, or the export map names no key that reaches the
/// file, so the disagreement stands.
pub(super) fn keep(file: &WorkspacePath, sources: &[String], owner: &Owner) -> Option<Keep> {
    if !is_package_entry(sources) {
        return None;
    }
    let exports = sources
        .iter()
        .any(|source| source == "package.json exports");
    // A main or default entry is reached through the root of the package, which `import "pkg"`
    // names. An export map names its own key, and no key that reaches the file is a disagreement.
    let publishable = |name: &String, export| Keep::Publishable { package: name.clone(), export };
    match (owner, exports) {
        (Owner::Package { name, private, reach }, true) => reach.clone().map(|export| {
            if *private {
                Keep::Private(Limit::RetainedByPackageExports { package: name.clone(), export })
            } else {
                publishable(name, export)
            }
        }),
        (Owner::Package { name, private: false, .. }, false) => Some(publishable(name, ".".to_owned())),
        (_, false) => Some(Keep::Private(Limit::RetainedByEntry {
            file: file.as_str().to_owned(),
            source: sources.join(", "),
        })),
        (Owner::Standalone, true) => None,
    }
}

/// Whether every source is one of a package's own entries. No source at all keeps nothing.
pub(super) fn is_package_entry(sources: &[String]) -> bool {
    !sources.is_empty()
        && sources
            .iter()
            .all(|source| PACKAGE_SOURCES.contains(&source.as_str()))
}

/// Whether no source is one of a package's own entries, which another package may import a type from.
pub(super) fn is_only_run(sources: &[String]) -> bool {
    !sources.is_empty()
        && sources
            .iter()
            .all(|source| !PACKAGE_SOURCES.contains(&source.as_str()))
}
