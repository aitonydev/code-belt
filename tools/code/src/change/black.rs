//! The project's own Black. A new name is longer or shorter than the old one, so a line that it
//! stands on can need another layout, and a project that checks its layout would then fail.

use std::path::{Path, PathBuf};

use code_contract::ChangeRefusal;

use super::Edited;
use super::layout::Staged;
use super::process;
use crate::Ending;
use crate::clock::Monotonic;

pub(crate) struct Black {
    program: PathBuf,
}

impl Black {
    pub(crate) fn of(root: &Path) -> Option<Self> {
        process::of_environment(root, "black").map(|program| Self { program })
    }

    /// Lays out the staged texts in one run; a text that Black cannot read stays as it is.
    pub(super) fn run(&self, root: &Path, folder: &Path, staged: &[Staged], stop: &dyn Fn() -> bool) -> Result<(), Ending> {
        let settings = root.join("pyproject.toml");
        let configured = settings
            .is_file()
            .then(|| ["--config".to_owned(), shown(&settings)]);
        let check: Vec<String> = [shown(&self.program), "--quiet".to_owned()]
            .into_iter()
            .chain(configured.into_iter().flatten())
            .chain(staged.iter().flat_map(Staged::paths).map(shown))
            .collect();
        let cache = [("BLACK_CACHE_DIR", folder.as_os_str().to_owned())];
        process::run_listing(root, &check, &cache, stop, &Monotonic)?;
        Ok(())
    }
}

/// The two texts of each file, under names of their own.
pub(super) fn stage(folder: &Path, files: Vec<Edited>) -> std::io::Result<Vec<Staged>> {
    files
        .into_iter()
        .enumerate()
        .map(|(index, file)| staged(folder, index, file))
        .collect()
}

/// The two texts of a file under names of their own, of the file's kind.
fn staged(folder: &Path, index: usize, file: Edited) -> std::io::Result<Staged> {
    let kind = Path::new(file.file.as_str())
        .extension()
        .map_or_else(|| "py".into(), |kind| kind.to_string_lossy());
    let before = folder.join(format!("before{index}.{kind}"));
    let after = folder.join(format!("after{index}.{kind}"));
    Staged::write(file, before, after)
}

pub(super) fn not_staged(error: &std::io::Error) -> Ending {
    let reason = format!("the texts for the project's Black could not be staged: {error}");
    super::refused(ChangeRefusal::UnsupportedWriter { reason }).into()
}

fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
