//! The imports of a moved Go folder. An import path is the path of the module and the folder inside
//! it, so each import of a package of the folder follows from the `go.mod` that holds it.

use std::ops::Range;
use std::path::Path;

use code_contract::WorkspacePath;

use super::super::Ending;
use super::super::module_move::{Edits, unsupported};
use super::{Folder, Texts, replacement};
use crate::graph::go_module_path;
use crate::provider::{Language, Replacement};

pub(super) fn edits(folder: &Folder<'_>, texts: &Texts) -> Result<Edits, Ending> {
    let (Some((module, at)), Some((destination, to))) = (module_of(folder.from, texts), module_of(folder.to, texts)) else {
        return Err(unsupported(format!(
            "no go.mod holds both {} and {}, so its import path is unknown",
            folder.from, folder.to
        )));
    };
    // A folder with its own `go.mod` keeps its import path wherever it lies.
    if folder
        .files
        .iter()
        .any(|file| file.as_str() == format!("{}/go.mod", folder.from))
    {
        return Ok(Edits::new());
    }
    let (old, new) = (
        import_path(&module, &at, folder.from),
        import_path(&destination, &to, folder.to),
    );
    let is_go = |file: &WorkspacePath| Language::of(Path::new(file.as_str())) == Some(Language::Go);
    texts
        .iter()
        .filter(|(file, text)| is_go(file) && text.contains(&old))
        .map(|(file, text)| Ok((file.clone(), edits_of(file, text, (&old, &new))?)))
        .collect()
}

/// The edits of each import of one file that names the old path or a package inside it.
fn edits_of(file: &WorkspacePath, text: &str, (old, new): (&str, &str)) -> Result<Vec<Replacement>, Ending> {
    let inside = |at: &Range<usize>| {
        text.get(at.clone())
            .and_then(|path| path.strip_prefix(old))
            .filter(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    crate::syntax::import_places(text, file)
        .ok_or_else(|| unsupported(format!("{file} does not parse, so its imports are unknown")))?
        .into_iter()
        .filter_map(|at| inside(&at).map(|rest| (at, format!("{new}{rest}"))))
        .map(|(at, path)| replacement(file, text, at, path))
        .collect()
}

/// The path and the folder of the module that holds `path`, from the nearest `go.mod` above it.
fn module_of(path: &WorkspacePath, texts: &Texts) -> Option<(String, String)> {
    Path::new(path.as_str())
        .ancestors()
        .skip(1)
        .find_map(|folder| {
            let manifest = WorkspacePath::parse(folder.join("go.mod").to_str()?).ok()?;
            let module = go_module_path(texts.get(&manifest)?)?;
            Some((module, folder.to_str()?.to_owned()))
        })
}

fn import_path(module: &str, at: &str, folder: &WorkspacePath) -> String {
    let inside = folder
        .as_str()
        .strip_prefix(at)
        .unwrap_or(folder.as_str())
        .trim_start_matches('/');
    format!("{module}/{inside}")
}
