//! The style of a change in a project that keeps one: the order of the imports of a Python file,
//! and the layout of the project's own formatter.

use std::path::Path;

use code_contract::WorkspacePath;

use crate::{Code, change, workspace};

use super::Ending;
use super::module_move::Edits;
use super::python_imports::is_python;
use crate::provider::Language;

impl Code {
    /// Keeps the style of each file of `edits` that had it before the change: the order of its
    /// imports, then its layout by the project's own formatter. `new_places` are the files that
    /// the change gives a new path.
    pub(super) fn keep_style<'a>(
        &self,
        edits: &mut Edits,
        new_places: impl IntoIterator<Item = &'a WorkspacePath>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        self.keep_imports_sorted(edits, new_places, stop)?;
        let root = self.workspace.as_path();
        if let Some(formatter) = change::Formatter::of_python(root) {
            lay_out(root, &formatter, edits, is_python, stop)?;
        }
        self.keep_java_layout(edits, stop)
    }

    /// Keeps the layout of each Java file of `edits` that the project's own formatter had laid out
    /// before the change.
    pub(super) fn keep_java_layout(&self, edits: &mut Edits, stop: &dyn Fn() -> bool) -> Result<(), Ending> {
        let root = self.workspace.as_path();
        match change::Formatter::of_java(root) {
            Some(formatter) => lay_out(root, &formatter, edits, is_java, stop),
            None => Ok(()),
        }
    }
}

/// Gives each edited file that `reads` takes, and that `formatter` had nothing to change in, the
/// layout of the formatter.
fn lay_out(
    root: &Path,
    formatter: &change::Formatter,
    edits: &mut Edits,
    reads: fn(&WorkspacePath) -> bool,
    stop: &dyn Fn() -> bool,
) -> Result<(), Ending> {
    let files = edits
        .iter()
        .filter(|(file, made)| reads(file) && !made.is_empty())
        .map(|(file, made)| {
            let before = workspace::target_text(root, file)?;
            let after = change::edited_text(file, &before, made)?;
            Ok(change::Edited { file: file.clone(), before, after })
        })
        .collect::<Result<Vec<_>, Ending>>()?;
    if files.is_empty() {
        return Ok(());
    }
    for (change::Edited { file, before, after }, laid_out) in formatter.kept(root, files, stop)? {
        let layout = change::changed_lines(&file, &after, &laid_out)?;
        if let Some(made) = edits.get_mut(&file).filter(|_| !layout.is_empty()) {
            *made = change::compose(&file, &before, made, &layout)?;
        }
    }
    Ok(())
}

fn is_java(file: &WorkspacePath) -> bool {
    Language::of(Path::new(file.as_str())) == Some(Language::Java)
}
