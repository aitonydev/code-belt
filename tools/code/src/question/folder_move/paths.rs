//! The texts that lead to a moved folder by a path: a build file, a script, a documentation link, or
//! a string in code. A path counts when it resolves to the folder or into it, from the root of the
//! workspace or from the folder of the file that writes it. A path inside the folder that leads out
//! of it is written again when the folder changes its depth.

use std::path::{Component, Path, PathBuf};

use code_contract::{ChangeGap, Position, WorkspacePath};

use super::super::Ending;
use super::super::module_move::Edits;
use super::{Folder, Texts, replacement};
use crate::provider::{Language, Replacement};

const ALIAS: &str = "this path may lead to the folder through an alias, which no server repaired";

const ROUTE: &str = "a literal here may hold the folder's name, which a framework puts in the route's id";

pub(super) fn edits(folder: &Folder<'_>, texts: &Texts) -> Result<(Edits, Vec<ChangeGap>), Ending> {
    let mut edits = Edits::new();
    let mut gaps = Vec::new();
    for (file, text) in texts
        .iter()
        .filter(|(file, text)| may_hold(folder, file, text))
    {
        let (repairs, unread) = edits_of(folder, file, text)?;
        edits.insert(file.clone(), repairs);
        let routes = route_names(file, text, name_of(folder));
        gaps.extend(
            [(unread, ALIAS), (routes, ROUTE)]
                .into_iter()
                .filter(|(at, _)| !at.is_empty())
                .map(|(at, reason)| ChangeGap::Search { gap: crate::answer::no_verdict(file.clone(), at, reason.to_owned()) }),
        );
    }
    edits.retain(|_, repairs| !repairs.is_empty());
    Ok((edits, gaps))
}

/// Whether the text could hold a path that the move changes.
fn may_hold(folder: &Folder<'_>, file: &WorkspacePath, text: &str) -> bool {
    let leads_out = folder.files.contains(file) && !folder.is_renamed_in_place();
    let name = name_of(folder);
    leads_out
        || text.contains(name)
        || (name.starts_with(['(', '[', '@']) && text.contains('\\') && crate::syntax::spelling::unescaped(text).contains(name))
}

/// The repaired paths of one text, and the places that may lead to the folder through an alias.
fn edits_of(folder: &Folder<'_>, file: &WorkspacePath, text: &str) -> Result<(Vec<Replacement>, Vec<Position>), Ending> {
    let mut repairs = Vec::new();
    let mut unread = Vec::new();
    for (start, written) in paths(text) {
        if let Some(new) = repaired(folder, file, written) {
            repairs.push(replacement(file, text, start..start + written.len(), new)?);
        } else if is_unread_alias(file, written, name_of(folder)) {
            unread.push(crate::pattern::position_of(text, start));
        }
    }
    Ok((repairs, unread))
}

pub(super) fn name_of<'a>(folder: &Folder<'a>) -> &'a str {
    folder.from.as_str().rsplit('/').next().unwrap_or_default()
}

/// Each path that the text spells, and where it starts: the longest runs of path characters that hold a
/// `/`. The full stop that ends a sentence is not part of one.
fn paths(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let part = |c: char| c.is_alphanumeric() || "_-./@~$+".contains(c);
    let mut next = 0;
    text.split_inclusive(move |c: char| !part(c))
        .filter_map(move |piece| {
            let start = next;
            next += piece.len();
            let run = piece
                .trim_end_matches(|c: char| !part(c))
                .trim_end_matches('.');
            run.contains('/').then_some((start, run))
        })
}

/// The path as it must be written after the move, or none when the old one still holds.
fn repaired(folder: &Folder<'_>, file: &WorkspacePath, written: &str) -> Option<String> {
    let target = normal(&Path::new(file.as_str()).parent()?.join(written));
    // A path that already leads to another file from beside its own file means that one.
    let elsewhere = target
        .as_deref()
        .is_some_and(|path| !holds(folder, path) && folder.root.join(path).symlink_metadata().is_ok());
    let from_root = (!written.starts_with('.') && !elsewhere)
        .then(|| normal(Path::new(written)))
        .flatten();
    if let Some(path) = from_root.filter(|path| holds(folder, path)) {
        return Some(format!(
            "{}{}",
            folder.moved(path.to_str()?),
            final_slash(written)
        ));
    }
    let leads_out = written.starts_with("../") && folder.files.contains(file) && elsewhere;
    let target = target.filter(|path| leads_out || holds(folder, path))?;
    let kept = beside(file.as_str(), &target, written)?;
    let new = beside(
        &folder.moved(file.as_str()),
        Path::new(&folder.moved(target.to_str()?)),
        written,
    )?;
    (new != written && new != kept).then_some(new)
}

fn holds(folder: &Folder<'_>, path: &Path) -> bool {
    path.starts_with(folder.from.as_str())
}

/// The path from beside a file to a target, in the style in which the old path was written.
fn beside(file: &str, target: &Path, written: &str) -> Option<String> {
    let path = relative(Path::new(file).parent()?, target)?;
    let dot = if written.starts_with("./") && !path.starts_with("..") {
        "./"
    } else {
        ""
    };
    Some(format!("{dot}{path}{}", final_slash(written)))
}

fn final_slash(written: &str) -> &'static str {
    if written.ends_with('/') { "/" } else { "" }
}

/// The literals in code that can hold the name of a route folder, such as `(group)`, `[id]` or `@slot`. No
/// path leads to the folder there, and nothing but the folder is spelled so. A name of word
/// characters alone is an ordinary word, which this does not name.
fn route_names(file: &WorkspacePath, text: &str, name: &str) -> Vec<Position> {
    let code = is_component(file) || Language::of(Path::new(file.as_str())) == Some(Language::TypeScript);
    if !code || !name.starts_with(['(', '[', '@']) {
        return Vec::new();
    }
    let lines = text.split_inclusive('\n').scan(0, |next, line| {
        let start = *next;
        *next += line.len();
        Some((start, line))
    });
    lines
        .flat_map(|(start, line)| {
            line.match_indices(name)
                .filter(|(at, _)| is_quoted(line, *at..at + name.len()))
                .map(move |(at, _)| start + at)
                .collect::<Vec<_>>()
        })
        .chain(crate::syntax::escaped_literals(file, text, name))
        .map(|at| crate::pattern::position_of(text, at))
        .collect()
}

/// Whether the bytes of a line stand between two quotes of one kind, with no such quote before them
/// that is left open.
fn is_quoted(line: &str, at: std::ops::Range<usize>) -> bool {
    ['"', '\'', '`'].into_iter().any(|quote| {
        let opened = line[..at.start].matches(quote).count() % 2 == 1;
        opened && line[at.end..].contains(quote)
    })
}

fn is_component(file: &WorkspacePath) -> bool {
    Path::new(file.as_str())
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| ["vue", "svelte", "astro"].contains(&extension))
}

/// Whether a file that no TypeScript server reads names the folder through an alias of its project.
fn is_unread_alias(file: &WorkspacePath, written: &str, name: &str) -> bool {
    let component = is_component(file);
    let alias = ["@/", "~/", "$"]
        .iter()
        .any(|start| written.starts_with(start));
    component && alias && written.split('/').any(|part| part == name)
}

/// The path without `.` and `..`; none when it leaves the workspace or starts at the root of the disk.
pub(super) fn normal(path: &Path) -> Option<PathBuf> {
    path.components()
        .try_fold(PathBuf::new(), |mut parts, part| match part {
            Component::Normal(name) => Some(parts.join(name)),
            Component::CurDir => Some(parts),
            Component::ParentDir => parts.pop().then_some(parts),
            Component::RootDir | Component::Prefix(_) => None,
        })
}

fn relative(folder: &Path, target: &Path) -> Option<String> {
    let shared = folder
        .components()
        .zip(target.components())
        .take_while(|(left, right)| left == right)
        .count();
    let up = folder.components().count() - shared;
    let mut parts: Vec<&str> = vec![".."; up];
    for part in target.components().skip(shared) {
        parts.push(part.as_os_str().to_str()?);
    }
    Some(parts.join("/"))
}
