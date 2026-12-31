//! The texts that name a Python package or a Java package by its full dotted name, such as a Django
//! setting, a `mock.patch` target or a Spring XML file. The language server repairs imports, not
//! these.

use std::collections::BTreeSet;
use std::path::Path;

use code_contract::WorkspacePath;

use super::super::Ending;
use super::super::module_move::{Edits, dotted_places, unsupported};
use super::{Folder, Texts, replacement};
use crate::provider::Language;

/// The edits of every whole dotted name of the folder. A package at the top of its search path has
/// a name of one word, which prose spells too. That word is repaired only where a module of the
/// package follows it, as in `click.termui`, or where a build file names it as an entry point.
pub(super) fn edits(folder: &Folder<'_>, texts: &Texts) -> Result<Edits, Ending> {
    let mut edits = Edits::new();
    for language in [Language::Python, Language::Java] {
        let Some(names) = Names::of(folder, texts, language)? else {
            continue;
        };
        for (file, text) in texts.iter().filter(|(_, text)| text.contains(&names.old)) {
            let repairs = names
                .places(file, text)
                .map(|at| replacement(file, text, at..at + names.old.len(), names.new.clone()))
                .collect::<Result<Vec<_>, _>>()?;
            edits.entry(file.clone()).or_default().extend(repairs);
        }
    }
    Ok(edits)
}

/// The dotted name of the folder before and after the move, in one language.
struct Names<'a> {
    language: Language,
    old: String,
    new: String,
    /// What must follow a name of one word.
    modules: Option<BTreeSet<&'a str>>,
}

impl<'a> Names<'a> {
    /// None when the folder holds no package of the language.
    fn of(folder: &'a Folder<'_>, texts: &Texts, language: Language) -> Result<Option<Self>, Ending> {
        if !folder.languages().contains(&language) {
            return Ok(None);
        }
        let Some(source) = source_folder(folder, texts, language) else {
            return Ok(None);
        };
        let inside = |path: &str| {
            let rest = Path::new(path).strip_prefix(&source).ok()?;
            Some(rest.to_str()?.replace('/', "."))
        };
        let (Some(old), Some(new)) = (inside(folder.from.as_str()), inside(folder.to.as_str())) else {
            return Err(unsupported(format!(
                "{} is outside {source}, the folder its packages are found from",
                folder.to
            )));
        };
        let modules = (!old.contains('.')).then(|| modules(folder));
        Ok(Some(Self { language, old, new, modules }))
    }

    /// Where the text names the folder. The server edits the code of its own language, where a
    /// `package` line of a file that stays keeps the old name, so only a string or a comment of
    /// that language is read here.
    fn places<'t>(&'t self, file: &'t WorkspacePath, text: &'t str) -> impl Iterator<Item = usize> + 't {
        let quotes = (Language::of(Path::new(file.as_str())) == Some(self.language))
            .then(|| crate::syntax::quotes(text, file).unwrap_or_default());
        dotted_places(text, &self.old)
            .filter(move |at| {
                quotes
                    .as_ref()
                    .is_none_or(|quotes| quotes.iter().any(|quote| quote.contains(at)))
            })
            .filter(|at| {
                let after = text.get(at + self.old.len()..).unwrap_or_default();
                self.modules
                    .as_ref()
                    .is_none_or(|modules| names_a_module(after, modules) || is_entry_point(after, file))
            })
    }
}

/// The first words that can follow the name of the folder: its files without their extension, and
/// its folders.
fn modules<'a>(folder: &'a Folder<'_>) -> BTreeSet<&'a str> {
    folder
        .files
        .iter()
        .filter_map(|file| {
            Path::new(file.as_str())
                .strip_prefix(folder.from.as_str())
                .ok()
        })
        .filter_map(|inside| inside.iter().next()?.to_str())
        .map(|name| name.split('.').next().unwrap_or(name))
        .filter(|name| !name.is_empty())
        .collect()
}

/// A regular expression writes the full stop as `\.`.
fn names_a_module(after: &str, modules: &BTreeSet<&str>) -> bool {
    let word = after
        .trim_start_matches('\\')
        .strip_prefix('.')
        .map(leading_word);
    word.is_some_and(|word| modules.contains(word))
}

/// Whether a build file of Python goes on with `:attribute`, as `cli = "shop:main"` does.
fn is_entry_point(after: &str, file: &WorkspacePath) -> bool {
    let builds = Path::new(file.as_str())
        .file_name()
        .is_some_and(|name| name == "pyproject.toml" || name == "setup.cfg" || name == "setup.py");
    builds
        && after
            .strip_prefix(':')
            .is_some_and(|rest| !leading_word(rest).is_empty())
}

fn leading_word(text: &str) -> &str {
    let end = text
        .find(|next: char| !(next.is_alphanumeric() || next == '_'))
        .unwrap_or(text.len());
    text.get(..end).unwrap_or_default()
}

/// The folder from which the dotted name of the package is read: above the topmost package of
/// Python, and what the `package` line of a Java file leaves of its path.
fn source_folder(folder: &Folder<'_>, texts: &Texts, language: Language) -> Option<String> {
    if language == Language::Java {
        return folder
            .files
            .iter()
            .filter(|file| Language::of(Path::new(file.as_str())) == Some(Language::Java))
            .find_map(|file| {
                let package = crate::syntax::links_of(texts.get(file)?, file)?.package;
                let at = Path::new(file.as_str()).parent()?.to_str()?;
                let source = at.strip_suffix(package.replace('.', "/").as_str())?;
                Some(source.trim_end_matches('/').to_owned())
            });
    }
    let is_package = |at: &Path| {
        at.join("__init__.py")
            .to_str()
            .and_then(|file| WorkspacePath::parse(file).ok())
            .is_some_and(|file| texts.contains_key(&file))
    };
    let above = Path::new(folder.from.as_str())
        .ancestors()
        .skip(1)
        .find(|at| !is_package(at))?;
    above.to_str().map(str::to_owned)
}
