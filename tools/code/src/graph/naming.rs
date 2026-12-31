//! Whether a gap of the module graph could hide a link to one file of the workspace.

use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::iter;
use std::path::{Component, Path, PathBuf};

use code_contract::{Gap, LanguageName, WorkspacePath};

use crate::syntax::formats::Format;
use crate::{format_queries, syntax, workspace};

/// The gaps that could name one file: an unread file or a document that spells its stem, and an
/// import that does not resolve and whose path could be the file's.
pub(crate) struct Naming<'n> {
    root: &'n Path,
    file: &'n WorkspacePath,
    stop: &'n dyn Fn() -> bool,
    packages: OnceCell<Option<BTreeSet<String>>>,
}

impl<'n> Naming<'n> {
    pub(crate) const fn new(root: &'n Path, file: &'n WorkspacePath, stop: &'n dyn Fn() -> bool) -> Self {
        Self { root, file, stop, packages: OnceCell::new() }
    }

    /// An unread file can name the file only by a path that spells its stem, or the name of its
    /// folder for an `index` file. An import that does not resolve can
    /// name the file only by a relative path that leads to it, by an alias whose last part spells
    /// it, or by the name of a package the workspace holds: a bare import of any other package
    /// resolves outside the workspace once it is installed. A link or a part of a document that
    /// Code Belt could not follow or read names the file only if the document spells its stem, as
    /// `can-delete` of a file judges it. Every other gap may.
    pub(crate) fn may_name(&self, gap: &Gap) -> bool {
        match gap {
            Gap::UnreadLanguage { file, .. } => self.stem_is_in(file, |text, name| {
                syntax::spelling::may_spell(Path::new(file.as_str()), text, iter::once(name))
            }),
            Gap::UnresolvedImport { file, specifier, .. } => package_name(specifier).map_or_else(
                || self.may_lead(file, specifier),
                |name| self.holds_package(name),
            ),
            Gap::NoVerdict { file, .. } | Gap::UnparsedFile { file, .. } if is_document(file) => {
                self.stem_is_in(file, format_queries::spells)
            }
            _ => true,
        }
    }
}

impl Naming<'_> {
    /// Whether `spells` finds the name that every path to the file spells in the text of `other`.
    /// Yes when the file has no such name, or `other` cannot be read.
    fn stem_is_in(&self, other: &WorkspacePath, spells: impl Fn(&str, &str) -> bool) -> bool {
        self.spoken_name()
            .is_none_or(|name| workspace::text(self.root, other).map_or(true, |text| spells(&text, name)))
    }

    fn holds_package(&self, name: &str) -> bool {
        self.packages
            .get_or_init(|| crate::conventions::package_names(self.root, self.stop))
            .as_ref()
            .is_none_or(|names| names.contains(name))
    }

    /// Whether a path or an alias that does not resolve could lead to the file. A relative path has
    /// one meaning, so it leads to the file or to its folder; an alias keeps the last part of the
    /// path. A specifier with no part to compare, such as a computed one, may lead anywhere.
    fn may_lead(&self, importer: &WorkspacePath, specifier: &str) -> bool {
        let file = Path::new(self.file.as_str());
        if specifier.starts_with("./") || specifier.starts_with("../") {
            let folder = Path::new(importer.as_str())
                .parent()
                .unwrap_or_else(|| Path::new(""));
            return joined(folder, specifier).is_none_or(|path| is_path_of(&path, file));
        }
        match (specifier.rsplit_once('/'), self.spoken_name()) {
            (Some((_, last)), Some(name)) if !last.is_empty() => [name, "index"].iter().any(|name| spells_file(last, name)),
            _ => true,
        }
    }

    /// The name that every path to the file spells: its stem, or its folder's name for an
    /// `index` file. `None` when the path has no such name, so every unread file may name it. A
    /// Ruby file has none: Rails loads it when its constant is named, without spelling its path.
    fn spoken_name(&self) -> Option<&str> {
        let path = Path::new(self.file.as_str());
        if syntax::language::of(path) == Some(LanguageName::Ruby) {
            return None;
        }
        match path.file_stem()?.to_str()? {
            "index" => path.parent()?.file_name()?.to_str(),
            stem => Some(stem),
        }
    }
}

/// Whether a file is a document whose links name files.
fn is_document(file: &WorkspacePath) -> bool {
    Format::of(Path::new(file.as_str())).is_some_and(|format| {
        matches!(
            format.language_name(),
            LanguageName::Html | LanguageName::Css | LanguageName::Markdown
        )
    })
}

/// The path that a relative specifier leads to from a folder, or none when it leaves the workspace.
fn joined(folder: &Path, specifier: &str) -> Option<PathBuf> {
    let mut path = folder.to_path_buf();
    for part in Path::new(specifier).components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::ParentDir if !path.pop() => return None,
            _ => {}
        }
    }
    Some(path)
}

/// Whether a path is the file's, with any extension or none, or its folder's, whose manifest or
/// `index` may lead to the file.
fn is_path_of(path: &Path, file: &Path) -> bool {
    let named = |path: &Path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
    };
    file.starts_with(path)
        || path.parent() == file.parent()
            && named(path)
                .zip(file.file_stem().and_then(|stem| stem.to_str()))
                .is_none_or(|(name, stem)| spells_file(&name, stem))
}

/// Whether the last part of a path is a file name, with any extension or none.
fn spells_file(last: &str, name: &str) -> bool {
    last.strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// The package a bare specifier names, or none for a relative or absolute path, a subpath import or
/// an alias that no package name can spell.
fn package_name(specifier: &str) -> Option<&str> {
    let mut segments = specifier.splitn(3, '/');
    let first = segments.next()?;
    let name_start = |part: &str| part.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit());
    let length = match first.strip_prefix('@') {
        Some(scope) if !scope.is_empty() => {
            let name = segments.next().filter(|name| name_start(name))?;
            first.len() + 1 + name.len()
        }
        None if name_start(first) => first.len(),
        _ => return None,
    };
    Some(&specifier[..length])
}

#[cfg(test)]
#[path = "../../tests/process/internal/unread_files.rs"]
mod process;
