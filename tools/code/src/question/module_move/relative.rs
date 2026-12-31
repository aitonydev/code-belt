//! The relative imports of Python that lead to a moved module or package through more than one part,
//! as `from ._transports.base import Transport` does. basedpyright 1.40.3 takes the first resolved
//! file of such an import for its last, so it names the module wrongly and leaves the import.

use std::ops::Range;
use std::path::Path;

use code_contract::WorkspacePath;

use super::super::Ending;
use super::super::folder_move::replacement;
use super::Edits;
use crate::syntax::python::{Import, imports};

/// The edits of every relative import that names `from`, which takes the name of `to` in the same
/// folder.
pub(super) fn edits<'t>(
    texts: impl Iterator<Item = (&'t WorkspacePath, &'t str)>,
    (from, to): (&WorkspacePath, &WorkspacePath),
) -> Result<Edits, Ending> {
    let module = Path::new(from.as_str()).with_extension("");
    let name = Path::new(to.as_str())
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let edits_of = |(file, text): (&WorkspacePath, &str)| {
        let edits = imports(text)
            .unwrap_or_default()
            .iter()
            .filter_map(|import| place(import, file, &module))
            .map(|at| replacement(file, text, at, name.to_owned()))
            .collect::<Result<_, _>>()?;
        Ok((file.clone(), edits))
    };
    texts.map(edits_of).collect()
}

/// Where a relative import of `file` names the module.
fn place(import: &Import, file: &WorkspacePath, module: &Path) -> Option<Range<usize>> {
    // A name with spaces around its dots is longer than its parts.
    let spelled = import.at.len() == import.dots + import.module.len();
    if import.dots == 0 || import.module.is_empty() || !spelled {
        return None;
    }
    let from = Path::new(file.as_str()).ancestors().nth(import.dots)?;
    let inside = module.strip_prefix(from).ok()?.to_str()?.replace('/', ".");
    let rest = import.module.strip_prefix(inside.as_str())?;
    let end = import.at.start + import.dots + inside.len();
    let last = inside.rsplit('.').next()?;
    (rest.is_empty() || rest.starts_with('.')).then(|| end - last.len()..end)
}

#[cfg(test)]
#[path = "relative_tests.rs"]
mod tests;
