//! The project's own `ruff format`. It reads a text on standard input with the name of its file,
//! so it reads the project's settings and its exclusions, and nothing is written.

use std::path::Path;

use code_contract::WorkspacePath;

use super::Edited;
use super::layout::unless_it_cannot;
use super::process;
use crate::Ending;
use crate::clock::Monotonic;

/// The files that say a project lays its Python out with `ruff format`, each with the line that does.
const SIGNS: [(&str, &str); 4] = [
    ("pyproject.toml", "[tool.ruff.format]"),
    ("ruff.toml", "[format]"),
    (".ruff.toml", "[format]"),
    (".pre-commit-config.yaml", "- id: ruff-format"),
];

pub(crate) struct RuffFormat {
    program: String,
}

impl RuffFormat {
    pub(crate) fn of(root: &Path) -> Option<Self> {
        process::of_environment(root, "ruff")
            .and_then(|path| path.to_str().map(str::to_owned))
            .map(|program| Self { program })
    }

    pub(crate) fn asked_for(root: &Path) -> bool {
        SIGNS.iter().any(|(file, sign)| {
            // A file that is not there, or is not text, says nothing about the formatter.
            std::fs::read_to_string(root.join(file)).is_ok_and(|text| text.lines().any(|line| line.trim() == *sign))
        })
    }

    pub(super) fn kept(
        &self,
        root: &Path,
        files: Vec<Edited>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<(Edited, String)>, Ending> {
        files
            .into_iter()
            .filter_map(|file| self.one(root, file, stop).transpose())
            .collect()
    }

    fn one(&self, root: &Path, file: Edited, stop: &dyn Fn() -> bool) -> Result<Option<(Edited, String)>, Ending> {
        if self.format(root, &file.file, &file.before, stop)?.as_ref() != Some(&file.before) {
            return Ok(None);
        }
        let laid_out = self.format(root, &file.file, &file.after, stop)?;
        Ok(laid_out.map(|text| (file, text)))
    }

    /// The text as ruff lays it out; none when ruff does not answer with a text, as for a file it
    /// cannot parse, and the change then keeps the text of its edits.
    fn format(&self, root: &Path, file: &WorkspacePath, text: &str, stop: &dyn Fn() -> bool) -> Result<Option<String>, Ending> {
        let command = [
            &self.program,
            "format",
            "--force-exclude",
            "--stdin-filename",
            file.as_str(),
            "-",
        ]
        .map(str::to_owned);
        let printed = process::filter(root, &command, text.as_bytes().to_vec(), stop, &Monotonic);
        unless_it_cannot(printed.map(|printed| String::from_utf8(printed).ok()))
    }
}
