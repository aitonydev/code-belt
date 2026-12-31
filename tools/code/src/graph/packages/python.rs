//! A Python import names a module by its path from a folder of the search path: the folder of the
//! importing file or one above it, a folder that holds a project's manifest, or that project's `src`.
//! An import runs the `__init__` of every package on the way, and pytest loads a `conftest.py`
//! for each test below its folder.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{FileRole, Gap, WorkspacePath};

use super::super::Graph;
use super::{link, unresolved};
use crate::provider::Language;
use crate::question::Ending;
use crate::shown::Text;
use crate::syntax;
use crate::syntax::python::Import;
use crate::workspace::Sources;

/// The modules of the workspace: each file by its path without an extension, or by its folder for an
/// `__init__` file.
struct Modules<'s> {
    files: BTreeMap<String, Vec<&'s WorkspacePath>>,
    /// Every folder that holds a Python file below it: a package needs no `__init__`.
    folders: BTreeSet<String>,
    /// The folders of the search path that every file shares.
    roots: BTreeSet<String>,
}

pub(super) fn add(root: &Path, sources: &Sources, graph: &mut Graph, stop: &dyn Fn() -> bool) -> Result<(), Ending> {
    let texts: Vec<_> = sources
        .iter()
        .filter(|(_, (language, _))| *language == Language::Python)
        .map(|(file, (_, text))| (file, text.as_str()))
        .collect();
    let modules = Modules::read(root, texts.iter().map(|(file, _)| *file));
    for (file, text) in texts {
        Ending::check_stop(stop)?;
        match syntax::python::imports(text) {
            Some(imports) => modules.link_file(&Text::new(file, text), imports, graph)?,
            None => graph
                .gaps
                .push(Gap::UnparsedFile { file: file.clone(), origin: syntax::origin_for(file) }),
        }
    }
    Ok(())
}

/// What an import names.
enum Named<'s> {
    Files(Vec<&'s WorkspacePath>),
    /// A module that no folder of the workspace holds.
    Outside,
    /// A module that a package of the workspace should hold and does not.
    Missing,
}

impl<'s> Modules<'s> {
    fn read(root: &Path, files: impl Iterator<Item = &'s WorkspacePath>) -> Self {
        let mut modules = Self { files: BTreeMap::new(), folders: BTreeSet::new(), roots: BTreeSet::from([String::new()]) };
        for file in files {
            let path = file
                .as_str()
                .rsplit_once('.')
                .map_or(file.as_str(), |(stem, _)| stem);
            let module = path.strip_suffix("/__init__").unwrap_or(path);
            modules
                .files
                .entry(module.to_owned())
                .or_default()
                .push(file);
            let above = Path::new(file.as_str())
                .ancestors()
                .skip(1)
                .filter_map(Path::to_str);
            modules.folders.extend(above.map(str::to_owned));
        }
        for folder in &modules.folders {
            let holds = |name: &str| root.join(folder).join(name).is_file();
            if ["pyproject.toml", "setup.py", "setup.cfg"]
                .into_iter()
                .any(holds)
            {
                modules
                    .roots
                    .extend([folder.clone(), joined(folder, "src")]);
            }
        }
        modules
    }

    /// Links a file to what its imports run and, for a test, to the `conftest.py` files that pytest loads.
    fn link_file(&self, text: &Text<'_>, imports: Vec<Import>, graph: &mut Graph) -> Result<(), Ending> {
        for import in imports {
            match self.named(text.file, &import) {
                Named::Files(files) => link(graph, text, &import.at, files)?,
                Named::Outside => {}
                Named::Missing => {
                    let specifier = format!("{}{}", ".".repeat(import.dots), import.module);
                    unresolved(graph, text, &import.at, specifier)?;
                }
            }
        }
        // The link has no text of its own, so it stands at the first character of the test.
        if let (FileRole::Test, Some(first)) = (FileRole::of(text.file), text.source.chars().next()) {
            link(
                graph,
                text,
                &(0..first.len_utf8()),
                self.configuring(text.file),
            )?;
        }
        Ok(())
    }

    fn named(&self, file: &WorkspacePath, import: &Import) -> Named<'s> {
        let folder = folder_of(file.as_str());
        let module = import.module.replace('.', "/");
        if import.dots > 0 {
            let base = (1..import.dots).try_fold(folder, |at, _| (!at.is_empty()).then(|| folder_of(at)));
            let found = base.and_then(|base| self.on_the_way(base, &module, &import.names));
            return found.map_or(Named::Missing, Named::Files);
        }
        let above = Path::new(folder).ancestors().filter_map(Path::to_str);
        let roots: BTreeSet<&str> = above.chain(self.roots.iter().map(String::as_str)).collect();
        let first = module.split('/').next().unwrap_or_default();
        let holding: Vec<&str> = roots
            .into_iter()
            .filter(|root| self.holds(&joined(root, first)))
            .collect();
        if holding.is_empty() {
            return Named::Outside;
        }
        let found: Vec<_> = holding
            .into_iter()
            .filter_map(|root| self.on_the_way(root, &module, &import.names))
            .flatten()
            .collect();
        if found.is_empty() {
            Named::Missing
        } else {
            Named::Files(found)
        }
    }

    /// The files that an import of `module` from `root` runs: the `__init__` of each package on the
    /// way, the module, and each of `names` that is a module of it. `None` when a part is absent.
    fn on_the_way(&self, root: &str, module: &str, names: &[String]) -> Option<Vec<&'s WorkspacePath>> {
        let mut at = root.to_owned();
        let mut found = Vec::new();
        for part in module.split('/').filter(|part| !part.is_empty()) {
            at = joined(&at, part);
            if !self.holds(&at) {
                return None;
            }
            found.extend(self.files.get(&at).into_iter().flatten());
        }
        if module.is_empty() {
            found.extend(self.files.get(&at).into_iter().flatten());
        }
        let taken = names
            .iter()
            .filter_map(|name| self.files.get(&joined(&at, name)));
        found.extend(taken.flatten());
        Some(found)
    }

    fn holds(&self, module: &str) -> bool {
        self.files.contains_key(module) || self.folders.contains(module)
    }

    /// Each `conftest.py` in the folder of a test or above it.
    fn configuring(&self, test: &WorkspacePath) -> Vec<&'s WorkspacePath> {
        Path::new(folder_of(test.as_str()))
            .ancestors()
            .filter_map(Path::to_str)
            .filter_map(|folder| self.files.get(&joined(folder, "conftest")))
            .flatten()
            .copied()
            .collect()
    }
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn joined(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}
