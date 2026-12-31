//! A Go import names a package, whose folder follows from the path of its module, and compiles all
//! its files. Inside a package a name of one file is in scope in every other, and `go test`
//! compiles each test file with its whole package.

use std::collections::BTreeMap;
use std::path::Path;

use code_contract::WorkspacePath;

use super::super::Graph;
use super::{Links, declaring, link};
use crate::question::Ending;
use crate::workspace;

type Packages<'s, 'l> = BTreeMap<(String, &'l str), Vec<&'s WorkspacePath>>;

pub(super) fn add(root: &Path, links: &Links<'_>, graph: &mut Graph) -> Result<(), Ending> {
    let mut packages = Packages::new();
    for (file, (_, found)) in links {
        packages
            .entry((folder(file), found.package.as_str()))
            .or_default()
            .push(file);
    }
    let names = declaring(links, |file, found, name| {
        (folder(file), found.package.as_str(), name)
    });
    let modules = modules(root, links);
    for (file, (text, found)) in links {
        let own = folder(file);
        let imports = found.imports.iter().map(|import| {
            (
                import.at.clone(),
                imported(&modules, &packages, &import.path),
            )
        });
        let spelled = found.names.iter().map(|(name, at)| {
            let files = names.get(&(own.clone(), found.package.as_str(), name.as_str()));
            (at.clone(), files.cloned().unwrap_or_default())
        });
        let tested = is_test(file).then(|| {
            let start = text.source.find("package").unwrap_or_default();
            (start..start + "package".len(), compiled(&packages, &own))
        });
        for (at, files) in imports.chain(spelled).chain(tested) {
            link(graph, text, &at, files)?;
        }
    }
    Ok(())
}

/// The files that an import path compiles, in each module of the workspace that holds it.
fn imported<'s>(modules: &BTreeMap<String, String>, packages: &Packages<'s, '_>, path: &str) -> Vec<&'s WorkspacePath> {
    modules
        .iter()
        .filter_map(|(module, at)| Some(inside(at, path.strip_prefix(module.as_str())?)))
        .flatten()
        .flat_map(|folder| compiled(packages, &folder))
        .collect()
}

/// The files that a package of the folder compiles outside its tests.
fn compiled<'s>(packages: &Packages<'s, '_>, folder: &str) -> Vec<&'s WorkspacePath> {
    packages
        .iter()
        .filter(|((at, _), _)| at == folder)
        .flat_map(|(_, files)| files.iter().copied())
        .filter(|file| !is_test(file))
        .collect()
}

fn is_test(file: &WorkspacePath) -> bool {
    file.as_str().ends_with("_test.go")
}

fn folder(file: &WorkspacePath) -> String {
    file.as_str()
        .rsplit_once('/')
        .map_or_else(String::new, |(folder, _)| folder.to_owned())
}

/// The folder that the rest of an import path names inside a module; `None` when the module's
/// path is only the start of a longer word.
fn inside(module: &str, rest: &str) -> Option<String> {
    if rest.is_empty() {
        return Some(module.to_owned());
    }
    let rest = rest.strip_prefix('/')?;
    Some(if module.is_empty() {
        rest.to_owned()
    } else {
        format!("{module}/{rest}")
    })
}

/// The path of each module of the workspace with the folder of its `go.mod`.
fn modules(root: &Path, links: &Links<'_>) -> BTreeMap<String, String> {
    let folders: std::collections::BTreeSet<String> = links
        .keys()
        .flat_map(|file| {
            Path::new(file.as_str())
                .ancestors()
                .skip(1)
                .filter_map(Path::to_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    folders
        .into_iter()
        .filter_map(|folder| {
            let manifest = if folder.is_empty() {
                "go.mod".to_owned()
            } else {
                format!("{folder}/go.mod")
            };
            let text = workspace::text(root, &WorkspacePath::parse(&manifest).ok()?).ok()?;
            Some((module_path(&text)?, folder))
        })
        .collect()
}

/// The path that the `module` line of a `go.mod` gives.
pub(crate) fn module_path(text: &str) -> Option<String> {
    let line = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("module"))?;
    let path = line.split("//").next()?.trim().trim_matches('"');
    (line.starts_with([' ', '\t']) && !path.is_empty()).then(|| path.to_owned())
}
