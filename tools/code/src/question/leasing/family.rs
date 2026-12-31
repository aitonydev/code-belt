//! Which worktrees of one repository a single rust-analyzer can serve.
//!
//! A worktree is a whole copy of the sources, and a server of its own for each costs minutes of
//! work and gigabytes of memory for code that is nearly the same. Two worktrees are of one family
//! when Cargo builds the same crates from both: the same manifests, lock, configuration and
//! toolchain, the same target files, and the same code that runs at build time. They then differ
//! only in the text of files, and a server takes the text of an opened file from its client.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::WorkspacePath;
use toml_edit::{DocumentMut, Item};

use crate::provider::Language;
use crate::workspace::{self, Digests};

/// One worktree as it is now: the files that decide its family, and its Rust sources.
pub(crate) struct Tree {
    pub(crate) family: blake3::Hash,
    pub(crate) sources: Digests,
}

impl Tree {
    /// `None`: the worktree holds no Cargo project, or more files than one snapshot takes.
    pub(crate) fn read(root: &Path, stop: &dyn Fn() -> bool) -> Option<Self> {
        let files = workspace::capture(root, stop)?;
        let packages = packages(root, &files)?;
        let built = runs_at_build_time(&packages);
        let mut family = blake3::Hasher::new();
        for (file, digest) in &files {
            let folder = nearest(&packages, file);
            if decides_the_build(file) || folder.is_some_and(|folder| built.contains(folder)) {
                family
                    .update(file.as_str().as_bytes())
                    .update(digest.as_bytes());
            } else if folder.is_some_and(|folder| is_target_root(folder, file)) {
                family.update(file.as_str().as_bytes()).update(b"\0");
            }
        }
        let sources = files
            .into_iter()
            .filter(|(file, _)| Language::of(Path::new(file.as_str())) == Some(Language::Rust))
            .collect();
        Some(Self { family: family.finalize(), sources })
    }
}

/// What a manifest says of its package, for the packages that run while Cargo builds.
struct Package {
    name: String,
    is_macro: bool,
    dependencies: BTreeSet<String>,
    build_dependencies: BTreeSet<String>,
    /// What the workspace calls a package that it names differently: its members may say either.
    renamed: Vec<(String, String)>,
}

/// The packages by their folder, which is empty for the root.
type Packages = BTreeMap<String, Package>;

fn packages(root: &Path, files: &Digests) -> Option<Packages> {
    let manifests = files
        .keys()
        .filter(|file| file_name(file) == "Cargo.toml")
        .map(|file| {
            let folder = file
                .as_str()
                .trim_end_matches("Cargo.toml")
                .trim_end_matches('/');
            let manifest = workspace::text(root, file)
                .ok()?
                .parse::<DocumentMut>()
                .ok()?;
            Some((folder.to_owned(), Package::of(&manifest)))
        })
        .collect::<Option<Packages>>()?;
    (!manifests.is_empty()).then_some(manifests)
}

impl Package {
    fn of(manifest: &DocumentMut) -> Self {
        let said = |table: &str, key: &str| manifest.get(table)?.get(key);
        let is_macro = ["proc-macro", "proc_macro"]
            .iter()
            .any(|key| said("lib", key).and_then(Item::as_bool) == Some(true));
        Self {
            name: said("package", "name")
                .and_then(Item::as_str)
                .unwrap_or_default()
                .to_owned(),
            is_macro,
            dependencies: named_in(manifest, "dependencies"),
            build_dependencies: named_in(manifest, "build-dependencies"),
            renamed: said("workspace", "dependencies").map_or_else(Vec::new, renames),
        }
    }
}

/// The names of the packages in a table of dependencies, for every target platform.
fn named_in(manifest: &DocumentMut, table: &str) -> BTreeSet<String> {
    let platforms = manifest
        .get("target")
        .and_then(Item::as_table_like)
        .into_iter()
        .flat_map(|targets| targets.iter().filter_map(|(_, target)| target.get(table)));
    manifest
        .get(table)
        .into_iter()
        .chain(platforms)
        .filter_map(Item::as_table_like)
        .flat_map(|named| named.iter())
        .map(|(name, said)| {
            said.get("package")
                .and_then(Item::as_str)
                .unwrap_or(name)
                .to_owned()
        })
        .collect()
}

fn renames(dependencies: &Item) -> Vec<(String, String)> {
    dependencies
        .as_table_like()
        .into_iter()
        .flat_map(|named| named.iter())
        .filter_map(|(name, said)| Some((name.to_owned(), said.get("package")?.as_str()?.to_owned())))
        .collect()
}

/// The folders of the packages whose code runs while Cargo builds: the procedural macros, what the
/// build scripts use, and everything below them.
fn runs_at_build_time(packages: &Packages) -> BTreeSet<&str> {
    let mut wanted: Vec<&str> = packages
        .values()
        .flat_map(|package| {
            let itself = package.is_macro.then_some(package.name.as_str());
            itself
                .into_iter()
                .chain(package.build_dependencies.iter().map(String::as_str))
        })
        .collect();
    let renamed: BTreeSet<(&str, &str)> = packages
        .values()
        .flat_map(|package| &package.renamed)
        .map(|(said, meant)| (said.as_str(), meant.as_str()))
        .collect();
    let mut found = BTreeSet::new();
    while let Some(name) = wanted.pop() {
        let is_meant = |package: &Package| package.name == name || renamed.contains(&(name, package.name.as_str()));
        for (folder, package) in packages.iter().filter(|(_, package)| is_meant(package)) {
            if found.insert(folder.as_str()) {
                wanted.extend(package.dependencies.iter().map(String::as_str));
            }
        }
    }
    found
}

/// The folder of the package that a file belongs to.
fn nearest<'p>(packages: &'p Packages, file: &WorkspacePath) -> Option<&'p str> {
    Path::new(file.as_str())
        .ancestors()
        .skip(1)
        .filter_map(Path::to_str)
        .find_map(|folder| packages.get_key_value(folder))
        .map(|(folder, _)| folder.as_str())
}

fn file_name(file: &WorkspacePath) -> &str {
    file.as_str().rsplit('/').next().unwrap_or_default()
}

fn decides_the_build(file: &WorkspacePath) -> bool {
    matches!(
        file_name(file),
        "Cargo.toml" | "Cargo.lock" | "rust-toolchain" | "rust-toolchain.toml" | "rust-project.json" | "build.rs"
    ) || [".cargo/config", ".cargo/config.toml"]
        .iter()
        .any(|config| file.as_str().ends_with(config))
}

/// Whether Cargo would take the file for the root of a target because of where it stands.
fn is_target_root(package: &str, file: &WorkspacePath) -> bool {
    let within = file
        .as_str()
        .strip_prefix(package)
        .unwrap_or_default()
        .trim_start_matches('/');
    let is_rust = Path::new(within)
        .extension()
        .is_some_and(|extension| extension == "rs");
    match within.split('/').collect::<Vec<_>>().as_slice() {
        ["src", "main.rs" | "lib.rs"] | ["src", "bin", _, "main.rs"] | ["tests" | "examples" | "benches", _, "main.rs"] => true,
        ["src", "bin", _] | ["tests" | "examples" | "benches", _] => is_rust,
        _ => false,
    }
}
