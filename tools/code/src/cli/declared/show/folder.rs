//! The text of a folder answer: each source file of the folder in its ranking, with its role, the
//! freshness of its facts and its top-level declarations, and the call that gives the rest.

use ait_cli::count_noun as count;
use code_contract::{FolderEntry, Gap, Next, Outlined, WorkspacePath};

use super::file::meaning_lines;
use super::{freshness_words, gap_count};
use crate::cli::text::{line, next, role_word};

/// The text of a folder answer, with the state word and the gaps that the caller prints after it.
pub(super) fn folder_text(
    state: &str,
    folder: &WorkspacePath,
    entries: &[FolderEntry],
    rest: Option<&Next>,
    gaps: &[Gap],
) -> String {
    let mut text = String::new();
    line(
        &mut text,
        &format!(
            "{state}: {folder} · {}{}",
            count(entries.len(), "file"),
            gap_count(gaps)
        ),
    );
    for entry in entries {
        line(
            &mut text,
            &format!(
                "{}  {} · {}  {}",
                entry.file,
                role_word(entry.role),
                freshness_words(&entry.freshness),
                declared(&entry.file, &entry.declarations)
            ),
        );
        meaning_lines(&mut text, &entry.meaning);
        if let Some(more) = &entry.next {
            next(&mut text, more);
        }
    }
    if let Some(rest) = rest {
        next(&mut text, rest);
    }
    text
}

/// The most top-level names that the outline of a folder gives for one file.
const NAMES: usize = 40;

/// The declarations of one file of a folder on one line. `show` of the file gives their heads.
fn declared(file: &WorkspacePath, declarations: &[Outlined]) -> String {
    let all = names(declarations);
    let shown = all.get(..NAMES).unwrap_or(&all);
    let rest = match all.len() - shown.len() {
        0 => String::new(),
        rest => format!(" · +{rest} more at the top level: code-belt show {file}"),
    };
    format!(
        "{}: {}{rest}",
        count(all.len(), "top-level declaration"),
        shown.join(", ")
    )
}

/// `name:line` for each declaration, with its members in braces.
fn names(declarations: &[Outlined]) -> Vec<String> {
    declarations
        .iter()
        .map(|outlined| {
            let name = outlined.name.parts().last().map_or("", String::as_str);
            let at = outlined.declaration.lines.first;
            match names(&outlined.members).as_slice() {
                [] => format!("{name}:{at}"),
                members => format!("{name}:{at} {{{}}}", members.join(", ")),
            }
        })
        .collect()
}
