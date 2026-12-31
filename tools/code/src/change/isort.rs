//! The project's own isort. Its order comes from its own settings and its own version, so Code Belt runs
//! it on a text and does not imitate it.

use std::path::Path;

use code_contract::{ChangeRefusal, Provider, WorkspacePath};

use super::process;
use crate::Ending;
use crate::clock::Monotonic;

pub(crate) struct Isort {
    program: String,
}

impl Isort {
    pub(crate) fn of(root: &Path) -> Option<Self> {
        let program = match process::of_environment(root, "isort") {
            Some(path) => path.to_str().map(str::to_owned),
            None => process::on_path("isort").then(|| "isort".to_owned()),
        };
        program.map(|program| Self { program })
    }

    pub(crate) fn provider(&self, root: &Path, stop: &dyn Fn() -> bool) -> Result<Provider, Ending> {
        let version = self.answer(root, &["--version-number"], Vec::new(), stop)?;
        Ok(Provider { name: "isort".to_owned(), version: version.trim().to_owned() })
    }

    /// The text of `file` with its imports as isort orders them by the settings of the file
    /// `settings`; a file that those settings skip comes back as it is.
    pub(crate) fn sorted(
        &self,
        root: &Path,
        settings: &Path,
        (file, text): (&WorkspacePath, &str),
        stop: &dyn Fn() -> bool,
    ) -> Result<String, Ending> {
        let folder = root.join(settings);
        let folder = folder
            .parent()
            .unwrap_or(root)
            .to_string_lossy()
            .into_owned();
        let words = [
            "-",
            "--filename",
            file.as_str(),
            "--settings-path",
            &folder,
            "--filter-files",
        ];
        self.answer(root, &words, text.as_bytes().to_vec(), stop)
    }

    fn answer(&self, root: &Path, words: &[&str], input: Vec<u8>, stop: &dyn Fn() -> bool) -> Result<String, Ending> {
        let check: Vec<String> = std::iter::once(&self.program.as_str())
            .chain(words)
            .map(|&word| word.to_owned())
            .collect();
        let printed = process::filter(root, &check, input, stop, &Monotonic)?;
        String::from_utf8(printed).map_err(|_| {
            let reason = "isort answered with text that is not UTF-8".to_owned();
            super::refused(ChangeRefusal::UnsupportedWriter { reason }).into()
        })
    }
}
