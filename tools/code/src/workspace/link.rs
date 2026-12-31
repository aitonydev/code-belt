//! What a symbolic link and an entry that is not a regular file are to the scan.

use std::fs;
use std::path::Path;

use code_contract::{Gap, Refusal, WorkspacePath};
use ignore::DirEntry;

use crate::provider::Language;
use crate::syntax::formats::Format;

use super::gap::NOT_REGULAR;
use super::scan::is_source;
use super::walk::named;

/// What a symbolic link inside the workspace is to the scan.
pub(super) enum Link {
    /// It leads to a file inside the workspace: the file is read through the link.
    Source,
    /// It leads outside the workspace, or nowhere: it is not read, and a gap names it.
    Gap(Gap),
    /// A file of a language that no provider reads: the scan names it when its text holds the name.
    Unread,
    /// It leads to a folder inside the workspace, which the walk reads at its own path, or to
    /// something that is no source file.
    Nothing,
}

impl Link {
    /// Admits a source entry through the regular-file and symbolic-link policies.
    pub(super) fn for_entry(root: &Path, language: Language, entry: &DirEntry) -> Result<Self, Refusal> {
        let Some(kind) = entry.file_type() else {
            return Ok(Self::Nothing);
        };
        if kind.is_symlink() {
            return link(root, language, entry.path());
        }
        if kind.is_dir() {
            return Ok(Self::Nothing);
        }
        let path = entry.path();
        let selected = is_source(path, language)
            .then_some(Self::Source)
            .or_else(|| {
                unread_language(path)
                    .or_else(|| markup_template(path))
                    .map(|_| Self::Unread)
            });
        selected.map_or(Ok(Self::Nothing), |selected| {
            if kind.is_file() {
                Ok(selected)
            } else {
                not_regular(root, path).map(Self::Gap)
            }
        })
    }
}

/// The gap of an entry that is not a regular file, such as a FIFO, so that it is not read.
fn not_regular(root: &Path, path: &Path) -> Result<Gap, Refusal> {
    Ok(Gap::UnreadableFile { file: named(root, path)?, reason: NOT_REGULAR.to_owned() })
}

/// Source extensions whose declarations or references Code Belt cannot currently qualify.
const UNREAD: &[&str] = &[
    "astro", "vue", "svelte", "mdx", "erb", "ejs", "hbs", "njk", "liquid", "pug", "php", "cshtml", "razor", "py", "pyi", "sh",
    "bash", "rb", "go", "java", "kt", "kts", "cs", "swift", "c", "h", "cpp", "hpp",
];

/// The reason that a link which leads outside the workspace is not read.
const OUTSIDE: &str = "the symbolic link leads outside the workspace";

pub(crate) fn unread_language(path: &Path) -> Option<&str> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| UNREAD.contains(extension))
        .filter(|_| Language::of(path).is_none() && Format::of(path).is_none())
}

/// Markup that a template language may extend: Django, Jinja, Angular and Go templates are `.html`
/// files whose expressions name code. The text says whether it holds such an expression.
const MARKUP: &[&str] = &["html", "htm"];

/// The extension of a markup file that may be a template, which no provider reads.
pub(super) fn markup_template(path: &Path) -> Option<&str> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| MARKUP.contains(extension))
}

/// Whether markup holds code that may use a name: the expression syntax of a template language, or
/// a script of its own that imports a module.
pub(super) fn holds_code(text: &str) -> bool {
    ["{{", "{%", "<%"]
        .iter()
        .any(|opening| text.contains(opening))
        || (text.contains("<script") && text.contains("import"))
}

pub(super) fn unread_gap(file: WorkspacePath) -> Option<Gap> {
    let path = Path::new(file.as_str());
    let language = unread_language(path)
        .or_else(|| markup_template(path))?
        .to_owned();
    Some(Gap::UnreadLanguage { file, language })
}

fn link(root: &Path, language: Language, path: &Path) -> Result<Link, Refusal> {
    match fs::canonicalize(path) {
        Ok(target) => link_to(root, language, path, &target),
        Err(error) => broken_link(root, language, path, &error),
    }
}

/// A symbolic link that leads to nothing: a gap when its name is a source file, else nothing.
fn broken_link(root: &Path, language: Language, path: &Path, error: &std::io::Error) -> Result<Link, Refusal> {
    if !is_source(path, language) && unread_language(path).is_none() {
        return Ok(Link::Nothing);
    }
    Ok(Link::Gap(Gap::UnreadableFile {
        file: named(root, path)?,
        reason: format!("the symbolic link leads to nothing that can be read: {error}"),
    }))
}

/// A symbolic link at `path` that leads to `target`.
fn link_to(root: &Path, language: Language, path: &Path, target: &Path) -> Result<Link, Refusal> {
    let leads_outside = !target.starts_with(root);
    if target.is_dir() {
        return folder_link(root, path, leads_outside);
    }
    if !is_source(path, language) {
        return unread_link(root, path, target, leads_outside);
    }
    file_link(root, path, target, leads_outside)
}

/// A link to a file of an embedding language that no provider reads. It is read through the link
/// when it leads to a regular file inside the workspace. It is a gap when it leads outside the
/// workspace, which no other entry outside is read through, or when it leads to something that is
/// no regular file, since its text could refer to a symbol that the scan cannot examine.
fn unread_link(root: &Path, path: &Path, target: &Path, leads_outside: bool) -> Result<Link, Refusal> {
    if unread_language(path).is_none() {
        return Ok(Link::Nothing);
    }
    if leads_outside {
        return Ok(Link::Gap(Gap::UnreadableFile {
            file: named(root, path)?,
            reason: OUTSIDE.to_owned(),
        }));
    }
    Ok(if target.is_file() {
        Link::Unread
    } else {
        Link::Gap(not_regular(root, path)?)
    })
}

/// A link to a folder: a gap when the folder is outside the workspace. A folder inside it is read at
/// its own path, so the link adds nothing.
fn folder_link(root: &Path, path: &Path, leads_outside: bool) -> Result<Link, Refusal> {
    if !leads_outside {
        return Ok(Link::Nothing);
    }
    Ok(Link::Gap(Gap::UnreadableFolder {
        folder: named(root, path)?,
        reason: OUTSIDE.to_owned(),
    }))
}

/// A link to a source file: it is read through the link when it leads to a regular file inside the
/// workspace.
fn file_link(root: &Path, path: &Path, target: &Path, leads_outside: bool) -> Result<Link, Refusal> {
    if leads_outside {
        return Ok(Link::Gap(Gap::UnreadableFile {
            file: named(root, path)?,
            reason: OUTSIDE.to_owned(),
        }));
    }
    // Opening a FIFO for reading waits for a writer, so the kind is judged before any read.
    if !target.is_file() {
        return Ok(Link::Gap(not_regular(root, path)?));
    }
    Ok(Link::Source)
}
