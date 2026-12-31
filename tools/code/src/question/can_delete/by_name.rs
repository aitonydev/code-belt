//! Java loads a class by its qualified name from text that no reference reaches: `ServiceLoader`'s
//! `META-INF/services`, Spring's `spring.factories` and `.imports`, XML configuration and
//! `Class.forName`. Any other file that spells the name may load the class.

use std::borrow::Cow;
use std::io;
use std::path::Path;

use code_contract::{Gap, WorkspacePath};

use crate::provider::Language;
use crate::syntax::formats::Format;
use crate::{Code, syntax, workspace};

/// The name by which Java loads a top-level type of this file: its package, then its name.
pub(super) fn qualified_name(text: &str, name: &str) -> String {
    let package = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("package ")?.strip_suffix(';'))
        .map(str::trim);
    package.map_or_else(|| name.to_owned(), |package| format!("{package}.{name}"))
}

/// Why a file that spells a Java type's qualified name may load it.
pub(super) const JAVA_LOADS: &str = "the qualified name by which Java may load the class";

/// A gap for each unread input or file whose text spells one of the names.
pub(super) fn spelled_elsewhere(
    root: &Path,
    target: &WorkspacePath,
    names: &[String],
    skip: impl Fn(&WorkspacePath) -> bool,
    why: &str,
) -> Vec<Gap> {
    if names.is_empty() {
        return Vec::new();
    }
    workspace::entries(root)
        .into_iter()
        .filter_map(
            |entry| match read_entry(root, entry, |file| file != target && !skip(file)) {
                Input::Text { file, text } => spelling(file, &text, names, why),
                Input::NotRead(unread) => Some(unread.gap(target)),
                Input::OutsidePopulation => None,
            },
        )
        .collect()
}

fn spelling(file: WorkspacePath, text: &str, names: &[String], why: &str) -> Option<Gap> {
    let code = code_of(&file, text);
    let name = names.iter().find(|name| spells(&code, name))?;
    let reason = format!("it spells {name}, {why}");
    Some(crate::answer::no_verdict(file, Vec::new(), reason))
}

pub(super) enum Input {
    Text { file: WorkspacePath, text: String },
    NotRead(Unread),
    OutsidePopulation,
}

pub(super) struct Unread {
    file: Option<WorkspacePath>,
    reason: String,
}

impl Unread {
    pub(super) fn gap(self, target: &WorkspacePath) -> Gap {
        let Self { file, reason } = self;
        match file {
            Some(file) => Gap::UnreadableFile { file, reason },
            None => crate::answer::no_verdict(target.clone(), Vec::new(), reason),
        }
    }

    pub(super) fn in_folder(&self, folder: &Path) -> String {
        let path = self
            .file
            .as_ref()
            .map_or_else(|| folder.to_path_buf(), |file| folder.join(file.as_str()));
        format!("{} could not be read: {}", path.display(), self.reason)
    }
}

/// Reads files and file links in the caller's search population. Paths and reads that failed are evidence
/// gaps. As in the source corpus, a NUL byte identifies binary data outside declared text formats.
pub(super) fn read_entry(
    root: &Path,
    entry: Result<ignore::DirEntry, ignore::Error>,
    include: impl FnOnce(&WorkspacePath) -> bool,
) -> Input {
    let entry = match entry {
        Ok(entry) => entry,
        Err(error) => {
            return Input::NotRead(Unread { file: None, reason: error.to_string() });
        }
    };
    let selected = |kind: std::fs::FileType| kind.is_file() || (kind.is_symlink() && !links_a_folder(root, entry.path()));
    if !entry.file_type().is_some_and(selected) {
        return Input::OutsidePopulation;
    }
    let path = entry.path();
    let Some(file) = path
        .strip_prefix(root)
        .ok()
        .and_then(workspace::reported_path)
    else {
        let reason = format!("{} has a name that an answer cannot hold", path.display());
        return Input::NotRead(Unread { file: None, reason });
    };
    if !include(&file) {
        return Input::OutsidePopulation;
    }
    read_text(root, file)
}

/// Whether a link leads to a folder of the workspace, whose files are read at their own paths.
fn links_a_folder(root: &Path, link: &Path) -> bool {
    std::fs::canonicalize(link).is_ok_and(|target| target.starts_with(root) && target.is_dir())
}

fn read_text(root: &Path, file: WorkspacePath) -> Input {
    let read = workspace::open_input(root, &file).and_then(|(mut handle, size)| {
        let capacity = usize::try_from(size).map_or(1024 * 1024, |size| size.min(1024 * 1024));
        let mut bytes = Vec::with_capacity(capacity);
        io::copy(&mut handle, &mut bytes)
            .map(|_| bytes)
            .map_err(|error| error.to_string())
    });
    let text = read.and_then(|bytes| {
        (!bytes.contains(&0) || declared_text(Path::new(file.as_str())))
            .then(|| String::from_utf8(bytes))
            .transpose()
            .map_err(|error| format!("the file is not valid UTF-8: {error}"))
    });
    match text {
        Ok(Some(text)) => Input::Text { file, text },
        Ok(None) => Input::OutsidePopulation,
        Err(reason) => Input::NotRead(Unread { file: Some(file), reason }),
    }
}

fn declared_text(path: &Path) -> bool {
    let resource = path.extension().and_then(|extension| extension.to_str());
    Language::of(path).is_some()
        || Format::of(path).is_some()
        || matches!(
            resource,
            Some("properties" | "xml" | "factories" | "imports")
        )
        || path
            .parent()
            .is_some_and(|parent| parent.ends_with("META-INF/services"))
}

impl Code {
    /// A Java type that nothing refers to may still be loaded by its qualified name.
    pub(super) fn loaded_by_name(&self, value: &super::ImplicitUses<'_>, file: &WorkspacePath) -> Vec<Gap> {
        let [name] = value.name.parts() else {
            return Vec::new();
        };
        match workspace::target_text(&self.workspace, file) {
            Ok(text) => spelled_elsewhere(
                &self.workspace,
                file,
                &[qualified_name(&text, name)],
                |_| false,
                JAVA_LOADS,
            ),
            Err(refusal) => vec![crate::answer::no_verdict(
                file.clone(),
                Vec::new(),
                format!("its package could not be read for its qualified name: {refusal:?}"),
            )],
        }
    }
}

/// A comment of a Ruby file, or of its type signatures, calls nothing. Any other file is read whole.
fn code_of<'t>(file: &WorkspacePath, text: &'t str) -> Cow<'t, str> {
    let ruby = Path::new(file.as_str())
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| ["rb", "rbi", "rake", "gemspec", "ru"].contains(&extension));
    if ruby {
        syntax::ruby_code(text)
    } else {
        Cow::Borrowed(text)
    }
}

/// Whether the text spells the name whole: not as part of a longer name of Java or Ruby.
pub(super) fn spells(text: &str, name: &str) -> bool {
    occurrences(text, name) > 0
}

/// How many times the text spells the name whole.
pub(super) fn occurrences(text: &str, name: &str) -> usize {
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '?' | '!');
    text.match_indices(name)
        .filter(|(at, _)| {
            let before = text[..*at].chars().next_back();
            let after = text[at + name.len()..].chars().next();
            !before.is_some_and(part) && !after.is_some_and(part)
        })
        .count()
}

#[cfg(test)]
mod tests;
