//! The layout of the project's own formatter. A new name makes a line longer or shorter, and a
//! server writes new code in its own style, so a project that checks its layout would then fail.
//! Code Belt keeps the formatter's text of an edited file only where the file was laid out before.

use std::path::{Path, PathBuf};

use code_contract::WorkspacePath;

use super::black::{self, Black};
use super::maven_format::{self, MavenFormat};
use super::ruff_format::RuffFormat;
use crate::Ending;

/// A file, and its text before and after the edits of a change.
pub(crate) struct Edited {
    pub(crate) file: WorkspacePath,
    pub(crate) before: String,
    pub(crate) after: String,
}

/// The two texts of a file, written where a formatter that rewrites files reads them.
pub(super) struct Staged {
    file: Edited,
    before: PathBuf,
    after: PathBuf,
}

impl Staged {
    pub(super) fn write(file: Edited, before: PathBuf, after: PathBuf) -> std::io::Result<Self> {
        std::fs::write(&before, &file.before)?;
        std::fs::write(&after, &file.after)?;
        Ok(Self { file, before, after })
    }

    /// Where its old text and its new one stand.
    pub(super) fn paths(&self) -> [&Path; 2] {
        [&self.before, &self.after]
    }

    /// The file with the text that the formatter made of its new text, when the formatter left
    /// its old text as it was.
    fn laid_out(self) -> std::io::Result<Option<(Edited, String)>> {
        let was_laid_out = std::fs::read_to_string(&self.before)? == self.file.before;
        let text = std::fs::read_to_string(&self.after)?;
        Ok(was_laid_out.then_some((self.file, text)))
    }

    /// What a formatter that has run over `staged` made of each file that it had laid out.
    pub(super) fn read(staged: Vec<Self>) -> std::io::Result<Vec<(Edited, String)>> {
        staged
            .into_iter()
            .filter_map(|staged| staged.laid_out().transpose())
            .collect()
    }
}

pub(crate) enum Formatter {
    Black(Black),
    Ruff(RuffFormat),
    Maven(MavenFormat),
}

impl Formatter {
    /// The formatter that the project lays its Python out with, when its environment holds it: its
    /// ruff where it asks for `ruff format`, else its Black, else the ruff of a `ruff.toml`.
    pub(crate) fn of_python(root: &Path) -> Option<Self> {
        let ruff = || RuffFormat::of(root).map(Self::Ruff);
        if RuffFormat::asked_for(root) {
            return ruff();
        }
        let black = Black::of(root).map(Self::Black);
        black.or_else(|| root.join("ruff.toml").is_file().then(ruff).flatten())
    }

    /// The formatter that the project's Maven build lays its Java out with, when it names one.
    pub(crate) fn of_java(root: &Path) -> Option<Self> {
        MavenFormat::of(root).map(Self::Maven)
    }

    /// The files that the formatter had nothing to change in before the change, each with its
    /// text after the change as the formatter lays it out.
    pub(crate) fn kept(
        &self,
        root: &Path,
        files: Vec<Edited>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<(Edited, String)>, Ending> {
        match self {
            Self::Black(black) => rewritten(
                |folder| black::stage(folder, files),
                |folder, staged| black.run(root, folder, staged, stop),
            )?
            .map_err(|error| black::not_staged(&error)),
            Self::Ruff(ruff) => ruff.kept(root, files, stop),
            // Maven or the plugin may not be at hand, the build may need a file that the copy
            // does not hold, or it may take too long.
            Self::Maven(maven) => unless_it_cannot(
                rewritten(
                    |folder| maven_format::stage(root, folder, files),
                    |folder, _| maven.run(folder, stop),
                )
                .map(Result::unwrap_or_default),
            ),
        }
    }
}

/// What a formatter that rewrites files made of the texts. They are staged in a folder of their
/// own, which is removed however this returns.
fn rewritten(
    stage: impl FnOnce(&Path) -> std::io::Result<Vec<Staged>>,
    run: impl FnOnce(&Path, &[Staged]) -> Result<(), Ending>,
) -> Result<std::io::Result<Vec<(Edited, String)>>, Ending> {
    let staged = tempfile::tempdir().and_then(|folder| Ok((stage(folder.path())?, folder)));
    let (staged, folder) = match staged {
        Ok(staged) => staged,
        Err(error) => return Ok(Err(error)),
    };
    run(folder.path(), &staged)?;
    Ok(Staged::read(staged))
}

/// What a formatter made, or nothing when it could not run to its end: the edits then stay as
/// they are. A cancelled change still ends here.
pub(super) fn unless_it_cannot<T: Default>(made: Result<T, Ending>) -> Result<T, Ending> {
    match made {
        Ok(made) => Ok(made),
        Err(Ending::Cancelled) => Err(Ending::Cancelled),
        Err(Ending::Refused(_) | Ending::Unavailable(_)) => Ok(T::default()),
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
