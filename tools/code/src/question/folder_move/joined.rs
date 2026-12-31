//! The paths that code joins from parts beside its own file, such as
//! `path.join(__dirname, "..", "controllers")` and `Path(__file__).parent / "data"`. No import names
//! such a folder, and no single string holds its path. A part that means the moved folder takes its
//! new name. A path that starts at another value cannot be followed, so the plan names it.

use std::path::{Path, PathBuf};

use code_contract::{Gap, Position, WorkspacePath};

use crate::provider::Language;

use super::super::Ending;
use super::super::module_move::Edits;
use super::paths::{name_of, normal};
use super::{Folder, Texts, replacement};

/// What stands for the folder of the file itself.
const HERE: [&str; 6] = [
    "__dirname",
    "__dir__",
    "import.meta.dirname",
    "import.meta.dir",
    "dirname(fileURLToPath(import.meta.url))",
    "os.path.dirname(__file__)",
];
/// What stands for the file itself, whose folder is its `.parent`.
const THIS_FILE: [&str; 2] = ["Path(__file__)", "Path(__file__).resolve()"];
const QUOTES: [char; 3] = ['\'', '"', '`'];
const NOT_FOLLOWED: &str = "a path joined from parts here may lead to the moved folder";

/// Where the parts before a quoted name start.
enum Start {
    /// At the folder of the file: the parts after it.
    Here(PathBuf),
    /// At another value, in a call that joins a path.
    Elsewhere,
}

/// The repaired parts, and the places that a move does not follow.
pub(super) fn edits(folder: &Folder<'_>, texts: &Texts) -> Result<(Edits, Vec<Gap>), Ending> {
    let (mut edits, mut left) = (Edits::new(), Vec::new());
    let name = name_of(folder);
    for (file, text) in texts {
        let (renamed, open): (Vec<_>, Vec<_>) = quoted(text, name, joins_after_a_slash(file))
            .filter_map(|(start, part)| Some((start, is_followed(folder, file, name, &part)?)))
            .partition(|(_, followed)| *followed);
        let repaired = renamed.into_iter().map(|(start, _)| {
            let range = start..start + name.len();
            replacement(file, text, range, new_name(folder).to_owned())
        });
        edits.insert(file.clone(), repaired.collect::<Result<_, _>>()?);
        let at = open
            .into_iter()
            .map(|(start, _)| crate::pattern::position_of(text, start));
        left.extend(not_followed(file, at.collect()));
    }
    edits.retain(|_, of_file| !of_file.is_empty());
    Ok((edits, left))
}

/// Whether a part that may mean the folder takes the new name. None when it means another folder.
fn is_followed(folder: &Folder<'_>, file: &WorkspacePath, name: &str, part: &Start) -> Option<bool> {
    match part {
        Start::Here(parts) => leads_to(folder, file, &parts.join(name)).then(|| folder.is_renamed_in_place()),
        Start::Elsewhere => Some(false),
    }
}

fn not_followed(file: &WorkspacePath, at: Vec<Position>) -> Option<Gap> {
    (!at.is_empty()).then(|| crate::answer::no_verdict(file.clone(), at, NOT_FOLLOWED.to_owned()))
}

fn new_name<'a>(folder: &Folder<'a>) -> &'a str {
    folder.to.as_str().rsplit('/').next().unwrap_or_default()
}

fn leads_to(folder: &Folder<'_>, file: &WorkspacePath, joined: &Path) -> bool {
    let beside = Path::new(file.as_str()).parent();
    beside
        .and_then(|beside| normal(&beside.join(joined)))
        .as_deref()
        == Some(Path::new(folder.from.as_str()))
}

/// Each string that is the name alone and is a later part of a joined path, by the byte where the
/// name starts.
fn quoted<'t>(text: &'t str, name: &'t str, slash: bool) -> impl Iterator<Item = (usize, Start)> + 't {
    text.match_indices(name).filter_map(move |(start, _)| {
        let before = text.get(..start)?;
        let joined = before
            .strip_suffix('/')
            .filter(|before| slash && in_a_join(before));
        let before = joined.unwrap_or(before).strip_suffix(QUOTES)?;
        let quote = text.get(before.len()..)?.chars().next()?;
        let closed = text.get(start + name.len()..)?.starts_with(quote);
        Some((start, closed.then(|| start_of(before)).flatten()?))
    })
}

/// Node's `path.join` reads `/data` as a part. Python and `path.resolve` start again at the root.
fn joins_after_a_slash(file: &WorkspacePath) -> bool {
    Language::of(Path::new(file.as_str())) == Some(Language::TypeScript)
}

fn in_a_join(before: &str) -> bool {
    before
        .rsplit_once('(')
        .is_some_and(|(call, _)| call.ends_with("join"))
}

/// Reads the parts before a part backwards, to the value where the path starts.
fn start_of(mut before: &str) -> Option<Start> {
    let mut parts = Vec::new();
    loop {
        before = before.trim_end().strip_suffix([',', '/'])?.trim_end();
        if let Some(up) = folders_up(before) {
            let path = std::iter::repeat_n("..", up).chain(parts.into_iter().rev());
            return Some(Start::Here(path.collect()));
        }
        let Some((rest, part)) = last_string(before) else {
            return joins(before).then_some(Start::Elsewhere);
        };
        parts.push(part);
        before = rest;
    }
}

/// How many folders above the folder of the file the value at the end of the text stands for.
fn folders_up(before: &str) -> Option<usize> {
    if HERE.iter().any(|here| before.ends_with(here)) {
        return Some(0);
    }
    let file = before.trim_end_matches(".parent");
    let parents = (before.len() - file.len()) / ".parent".len();
    let is_this_file = THIS_FILE.iter().any(|this| file.ends_with(this));
    is_this_file.then(|| parents.checked_sub(1)).flatten()
}

/// The string literal at the end of the text, and what stands before it.
fn last_string(before: &str) -> Option<(&str, &str)> {
    let quote = before.chars().last().filter(|last| QUOTES.contains(last))?;
    before.strip_suffix(quote)?.rsplit_once(quote)
}

/// Whether the text ends inside a call that joins a path.
fn joins(before: &str) -> bool {
    before
        .rsplit_once('(')
        .is_some_and(|(call, _)| call.ends_with("join") || call.ends_with("resolve"))
}
