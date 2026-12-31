//! The import order of a change of Python names. A new name can sort elsewhere, and a project that
//! lints its imports, with Ruff or with isort, would then fail its own check.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use code_contract::{ChangeRefusal, WorkspacePath};

use crate::provider::{LOAD_BOUND, Language, Provider, RUFF, Replacement};
use crate::{Code, change, workspace};

use super::Ending;
use super::module_move::Edits;

/// The files that hold isort's settings, each with the section that does.
const ISORT_SETTINGS: [(&str, &str); 4] = [
    (".isort.cfg", "[settings]"),
    ("pyproject.toml", "[tool.isort]"),
    ("setup.cfg", "[isort]"),
    ("tox.ini", "[isort]"),
];

/// The edits that put the imports of a text of a file in order; none when they are in order.
type Sorting<'s> = dyn FnMut(&WorkspacePath, &str) -> Result<Vec<Replacement>, Ending> + 's;

/// The edits of `change imports` on a Python file of an isort project, and the program that made them.
type Organized = (
    Option<BTreeMap<WorkspacePath, Vec<Replacement>>>,
    code_contract::Provider,
);

/// The files of a change to sort, and the files that it gives a new path.
struct Sorted<'a> {
    files: Vec<WorkspacePath>,
    new_places: &'a [&'a WorkspacePath],
}

impl Code {
    /// Sorts the imports of each file of `edits` whose imports were in order before the change and
    /// would not be after it: with the project's own isort where its settings name one, with Ruff
    /// elsewhere. A file whose imports were not in order keeps the order that the edits give them,
    /// and so does every file that no installed program sorts. `new_places` are the files that the
    /// change gives a new path: the sorted text is judged with them there.
    pub(super) fn keep_imports_sorted<'a>(
        &self,
        edits: &mut Edits,
        new_places: impl IntoIterator<Item = &'a WorkspacePath>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        let (isorted, ruffed): (Vec<_>, Vec<_>) = edits
            .keys()
            .filter(|file| is_python(file))
            .cloned()
            .partition(|file| self.isort_settings(file).is_some());
        let new_places: Vec<_> = new_places
            .into_iter()
            .filter(|file| is_python(file))
            .collect();
        self.sort_with_ruff(
            Sorted { files: ruffed, new_places: &new_places },
            edits,
            stop,
        )?;
        self.sort_with_isort(
            Sorted { files: isorted, new_places: &new_places },
            edits,
            stop,
        )
    }

    fn sort_with_ruff(&self, sorted: Sorted<'_>, edits: &mut Edits, stop: &dyn Fn() -> bool) -> Result<(), Ending> {
        if sorted.files.is_empty() {
            return Ok(());
        }
        let ruff = match self.lease_profile(&RUFF, LOAD_BOUND, stop) {
            Ok(ruff) => ruff,
            Err(Ending::Unavailable(_)) => return Ok(()),
            Err(ending) => return Err(ending),
        };
        let root = self.workspace.as_path();
        super::leasing::ask_leased(ruff, false, |ruff: &mut Provider| -> Result<(), Ending> {
            sort_all(root, sorted, edits, &mut |file, text| {
                Ok(ruff.organized_text(file, text, stop)?)
            })
        })?;
        Ok(())
    }

    fn sort_with_isort(&self, sorted: Sorted<'_>, edits: &mut Edits, stop: &dyn Fn() -> bool) -> Result<(), Ending> {
        let root = self.workspace.as_path();
        let Some(isort) = change::Isort::of(root) else {
            return Ok(());
        };
        sort_all(root, sorted, edits, &mut |file, text| {
            let Some((settings, _)) = self.isort_settings(file) else {
                return Ok(Vec::new());
            };
            let ordered = isort.sorted(root, &settings, (file, text), stop)?;
            Ok(change::changed_lines(file, text, &ordered)?)
        })
    }

    /// The edits that put the imports of `text` in the order of the project's own isort, for
    /// `change imports`; `settings` is where the project configures it.
    pub(super) fn isorted(
        &self,
        file: &WorkspacePath,
        text: &str,
        (settings, section): &(PathBuf, &str),
        stop: &dyn Fn() -> bool,
    ) -> Result<Organized, Ending> {
        let root = self.workspace.as_path();
        let Some(isort) = change::Isort::of(root) else {
            let reason = format!(
                "{} sorts this file's imports with isort ({section}), and no isort is installed: install it in the project's environment (.venv/bin/isort) or put it on PATH",
                settings.display()
            );
            return Err(change::refused(ChangeRefusal::UnsupportedWriter { reason }).into());
        };
        let ordered = isort.sorted(root, settings, (file, text), stop)?;
        let edits = change::changed_lines(file, text, &ordered)?;
        let edits = (!edits.is_empty()).then(|| (file.clone(), edits));
        Ok((
            Some(edits.into_iter().collect()),
            isort.provider(root, stop)?,
        ))
    }

    /// The nearest file of the folders of `file` that configures isort, and its section.
    pub(super) fn isort_settings(&self, file: &WorkspacePath) -> Option<(PathBuf, &'static str)> {
        let folders = Path::new(file.as_str()).ancestors().skip(1);
        folders
            .flat_map(|folder| ISORT_SETTINGS.map(|(name, section)| (folder.join(name), section)))
            .find(|(path, section)| {
                std::fs::read_to_string(self.workspace.join(path))
                    .is_ok_and(|text| text.lines().any(|line| line.trim() == *section))
            })
    }
}

pub(super) fn is_python(file: &WorkspacePath) -> bool {
    Language::of(Path::new(file.as_str())) == Some(Language::Python)
}

fn sort_all(root: &Path, sorted: Sorted<'_>, edits: &mut Edits, sorting: &mut Sorting<'_>) -> Result<(), Ending> {
    let in_order = sorted
        .files
        .into_iter()
        .filter_map(|file| in_order(root, file, sorting).transpose())
        .collect::<Result<Vec<_>, _>>()?;
    // A module at a new path is taken for a third party's until a file is there.
    let _places = change::BriefPlaces::files_at(root, sorted.new_places.iter().copied())?;
    in_order
        .into_iter()
        .try_for_each(|(file, text)| sort_one(&file, &text, edits, sorting))
}

/// The file and its text, when the imports of the text as it is now are in order.
fn in_order(root: &Path, file: WorkspacePath, sorting: &mut Sorting<'_>) -> Result<Option<(WorkspacePath, String)>, Ending> {
    let text = workspace::target_text(root, &file)?;
    let unsorted = !sorting(&file, &text)?.is_empty();
    Ok((!unsorted).then_some((file, text)))
}

/// Sorts the imports of the text that the edits make of `file`.
fn sort_one(file: &WorkspacePath, text: &str, edits: &mut Edits, sorting: &mut Sorting<'_>) -> Result<(), Ending> {
    let Some(made) = edits.get_mut(file) else {
        return Ok(());
    };
    let ordered = sorting(file, &change::edited_text(file, text, made)?)?;
    if !ordered.is_empty() {
        *made = change::compose(file, text, made, &ordered)?;
    }
    Ok(())
}
