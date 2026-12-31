//! The places of a Rust rename that rust-analyzer resolves nothing at, settled by what the text of
//! their file says: the body of a macro, code that this build leaves out, and a package that the
//! workspace does not hold, such as the fuzz targets of a crate.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use code_contract::WorkspacePath;

use crate::syntax::rust::scope::{Inline, Names, Stands, is_standard};
use crate::workspace::{Candidate, Occurrence};

use super::Replacement;
use super::rename::Edits;

/// How many imports one name may pass through. A cycle of imports names nothing.
const IMPORTS: usize = 8;

/// The files that spell the target, with the places that the server renamed.
pub(super) struct ByScope<'c> {
    root: &'c Path,
    files: BTreeMap<&'c WorkspacePath, (Names<'c>, Vec<usize>)>,
    name: &'c str,
}

impl<'c> ByScope<'c> {
    pub(super) fn new(
        root: &'c Path,
        name: &'c str,
        candidates: &'c BTreeMap<WorkspacePath, Candidate>,
        edits: &Edits,
    ) -> Self {
        let files = candidates
            .iter()
            .filter_map(|(file, read)| {
                let edited = edits.get(file).map_or(&[][..], Vec::as_slice);
                Some((file, (Names::read(&read.text)?, renamed_in(read, edited))))
            })
            .collect();
        Self { root, files, name }
    }

    /// Whether the text says that a place names the target. None when it does not say.
    pub(super) fn names_the_target(&self, file: &WorkspacePath, place: &Occurrence) -> Option<bool> {
        let (names, _) = self.files.get(file)?;
        let (inline, stands) = names.at(&(place.start_byte..place.end_byte))?;
        self.judged(file, &inline, stands, IMPORTS)
    }

    fn judged(&self, file: &WorkspacePath, inline: &[String], stands: Stands, imports: usize) -> Option<bool> {
        let (_, renamed) = self.files.get(file)?;
        match stands {
            Stands::Item(at) => Some(renamed.contains(&at)),
            Stands::Import { at, .. } if renamed.contains(&at) => Some(true),
            Stands::Import { path, .. } | Stands::Path(path) => {
                self.at_the_end_of(file, inline, &path, imports.checked_sub(1)?)
            }
        }
    }

    fn at_the_end_of(&self, file: &WorkspacePath, inline: &[String], path: &[String], imports: usize) -> Option<bool> {
        let (name, module) = path.split_last()?;
        if is_standard(path) {
            return Some(false);
        }
        if name != self.name {
            return None;
        }
        let from = module_of(file)?.join(inline.iter().collect::<PathBuf>());
        let in_module = self.folder(file, &from, module).and_then(|folder| {
            let (file, inline) = self.file_of(&folder)?;
            let stands = self.files.get(file)?.0.bound(&inline, name)?;
            self.judged(file, &inline, stands, imports)
        });
        in_module.or_else(|| self.is_a_renamed_variant(module.last()?))
    }

    /// Whether the variant of that name is renamed in every enum that is called `of`.
    fn is_a_renamed_variant(&self, of: &str) -> Option<bool> {
        let mut variants = self.files.values().flat_map(|(names, renamed)| {
            names
                .variants(of, self.name)
                .into_iter()
                .map(|at| renamed.contains(&at))
        });
        let first = variants.next()?;
        variants.all(|other| other == first).then_some(first)
    }

    /// The folder that a module's children live in, which stands for the module itself.
    fn folder(&self, file: &WorkspacePath, from: &Path, module: &[String]) -> Option<PathBuf> {
        let (first, rest) = module.split_first()?;
        let start = match first.as_str() {
            "crate" => crate_root(Path::new(file.as_str()))?,
            "self" => from.to_path_buf(),
            "super" => from.parent()?.to_path_buf(),
            "Self" => return None,
            name => self
                .child(from, name)
                .or_else(|| self.package(file, name))?,
        };
        rest.iter()
            .try_fold(start, |folder, segment| match segment.as_str() {
                "super" => folder.parent().map(Path::to_path_buf),
                name => Some(folder.join(name)),
            })
    }

    fn child(&self, from: &Path, name: &str) -> Option<PathBuf> {
        let folder = from.join(name);
        self.file_of(&folder).map(|_| folder)
    }

    /// The file that holds a module, and the module's place inside that file.
    fn file_of(&self, folder: &Path) -> Option<(&'c WorkspacePath, Inline)> {
        let holds = [
            folder.with_extension("rs"),
            folder.join("mod.rs"),
            folder.join("lib.rs"),
            folder.join("main.rs"),
        ];
        let mut held = holds.iter().filter_map(|path| {
            self.files
                .keys()
                .find(|file| Path::new(file.as_str()) == path)
        });
        match (held.next(), held.next()) {
            (Some(file), None) => Some((file, Inline::new())),
            (None, _) => {
                let (file, mut inline) = self.file_of(folder.parent()?)?;
                inline.push(folder.file_name()?.to_str()?.to_owned());
                self.files
                    .get(file)?
                    .0
                    .declares_module(&inline)
                    .then_some((file, inline))
            }
            _ => None,
        }
    }

    /// The root module of the package that a file calls `name`: its own, or one that its manifest
    /// takes from a folder of the workspace.
    fn package(&self, file: &WorkspacePath, name: &str) -> Option<PathBuf> {
        let folder = Path::new(file.as_str())
            .ancestors()
            .skip(1)
            .find(|folder| self.root.join(folder).join("Cargo.toml").is_file())?;
        let manifest = self.manifest(folder)?;
        if called(&manifest)? == name {
            return Some(folder.join("src"));
        }
        let path = ["dependencies", "dev-dependencies"]
            .iter()
            .filter_map(|table| manifest.get(table)?.as_table_like())
            .flat_map(toml_edit::TableLike::iter)
            .find(|(key, _)| key.replace('-', "_") == name)?
            .1
            .get("path")?
            .as_str()?;
        let folder = within(&folder.join(path))?;
        (called(&self.manifest(&folder)?)? == name).then(|| folder.join("src"))
    }

    fn manifest(&self, folder: &Path) -> Option<toml_edit::DocumentMut> {
        std::fs::read_to_string(self.root.join(folder).join("Cargo.toml"))
            .ok()?
            .parse()
            .ok()
    }
}

/// The name that Rust code uses for the library of a package.
fn called(manifest: &toml_edit::DocumentMut) -> Option<String> {
    let package = manifest.get("package")?.get("name")?.as_str()?;
    let library = manifest
        .get("lib")
        .and_then(|library| library.get("name")?.as_str());
    Some(library.unwrap_or(package).replace('-', "_"))
}

/// Where the renamed places of a file start.
fn renamed_in(read: &Candidate, edits: &[Replacement]) -> Vec<usize> {
    read.occurrences
        .iter()
        .filter(|place| edits.iter().any(|edit| edit.span.start() == place.position))
        .map(|place| place.start_byte)
        .collect()
}

/// The folder of the children of the module that a file holds.
fn module_of(file: &WorkspacePath) -> Option<PathBuf> {
    let path = Path::new(file.as_str());
    match path.file_name()?.to_str()? {
        "lib.rs" | "main.rs" | "mod.rs" => path.parent().map(Path::to_path_buf),
        _ => Some(path.with_extension("")),
    }
}

fn crate_root(file: &Path) -> Option<PathBuf> {
    file.ancestors()
        .find(|folder| folder.file_name().is_some_and(|name| name == "src"))
        .map(Path::to_path_buf)
}

/// A path without `..`, or nothing when it leaves the workspace.
fn within(path: &Path) -> Option<PathBuf> {
    path.components()
        .try_fold(PathBuf::new(), |mut folder, part| {
            match part {
                Component::ParentDir => folder.pop().then_some(())?,
                Component::Normal(name) => folder.push(name),
                Component::CurDir => {}
                Component::RootDir | Component::Prefix(_) => return None,
            }
            Some(folder)
        })
}
