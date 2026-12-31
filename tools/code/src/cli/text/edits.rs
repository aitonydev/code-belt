//! The edits of a change as text. A reader checks a few edits place by place; of a thousand it
//! needs to know where they are, and `--json` keeps every place.

use std::collections::BTreeMap;

use code_contract::{Edit, Mentions, WorkspacePath};

use ait_cli::count_noun as count;

use super::lines::line;

/// The most edits whose places are listed, and the most files whose names are.
const LISTED: usize = 100;

/// The most folders that stand for the files of a large change.
const FOLDERS: usize = 25;

/// Each edit of a change under its file, or the folders of a change too large to read.
pub(super) fn edit_lines(text: &mut String, edits: &[Edit]) {
    match one_new_name(edits) {
        _ if edits.len() > LISTED => folder_lines(text, edits),
        Some(name) => {
            line(
                text,
                &format!("each edit writes {name}, at line:column of the old name"),
            );
            for (file, held) in by_file(edits) {
                let places: Vec<String> = held
                    .iter()
                    .map(|edit| edit.span.start().to_string())
                    .collect();
                line(text, &format!("  {file}  {}", places.join(", ")));
            }
        }
        None => every_edit(text, edits),
    }
}

/// The files of one list, under its label, or nothing when the list is empty.
pub(super) fn files_line(text: &mut String, label: &str, files: &[WorkspacePath]) {
    let names: Vec<&str> = files.iter().map(WorkspacePath::as_str).collect();
    match files.len() {
        0 => {}
        1..=LISTED => line(text, &format!("{label}: {}", names.join(", "))),
        many => line(
            text,
            &format!("{label}: {}, listed by --json", count(many, "file")),
        ),
    }
}

/// The lines that still spell the old name of a rename, by file, or how many when it is a common word.
pub(super) fn mention_lines(text: &mut String, mentions: Option<&Mentions>) {
    let files = match mentions {
        None => return,
        Some(Mentions::Counted { lines }) => {
            let said =
                format!("{lines} lines still spell the old name outside its code, not edited; too common a word to list");
            return line(text, &said);
        }
        Some(Mentions::Listed { files }) => files,
    };
    line(
        text,
        "still spelled outside its code, not edited; read each line:",
    );
    for held in files {
        let places: Vec<String> = held.lines.iter().map(ToString::to_string).collect();
        line(text, &format!("  {}  {}", held.file, places.join(", ")));
    }
}

/// The text that every edit of a rename writes. `None`: the edits differ, or there is only one.
fn one_new_name(edits: &[Edit]) -> Option<&str> {
    let (first, rest) = edits.split_first()?;
    let name = first.new_text.as_str();
    let is_a_name = !name.is_empty() && !name.contains(char::is_whitespace);
    let same = |edit: &Edit| edit.new_text == name && edit.span.start().line == edit.span.end().line;
    (is_a_name && !rest.is_empty() && edits.iter().all(same)).then_some(name)
}

fn by_file(edits: &[Edit]) -> impl Iterator<Item = (&WorkspacePath, &[Edit])> {
    edits
        .chunk_by(|one, next| one.span.file() == next.span.file())
        .filter_map(|held| Some((held.first()?.span.file(), held)))
}

fn folder_lines(text: &mut String, edits: &[Edit]) {
    let writes = one_new_name(edits).map_or_else(String::new, |name| format!(", each writing {name}"));
    line(
        text,
        &format!("edits by folder{writes}; --json lists every place"),
    );
    let folders = (1..=8)
        .rev()
        .map(|depth| folders(edits, depth))
        .find(|folders| folders.len() <= FOLDERS)
        .unwrap_or_else(|| folders(edits, 1));
    for (folder, (edits, files)) in folders {
        line(
            text,
            &format!(
                "  {folder}  {} in {}",
                count(edits, "edit"),
                count(files, "file")
            ),
        );
    }
}

/// The edits and the files below each folder, named by at most `depth` parts of its path.
fn folders(edits: &[Edit], depth: usize) -> BTreeMap<String, (usize, usize)> {
    let mut folders = BTreeMap::new();
    for (file, held) in by_file(edits) {
        let parts: Vec<&str> = file.as_str().split('/').collect();
        let named = parts.len().saturating_sub(1).min(depth);
        let folder: String = parts
            .iter()
            .take(named)
            .flat_map(|part| [*part, "/"])
            .collect();
        let name = if folder.is_empty() {
            "./".to_owned()
        } else {
            folder
        };
        let (edits, files) = folders.entry(name).or_insert((0, 0));
        *edits += held.len();
        *files += 1;
    }
    folders
}

/// `    2:17–22  hello`, under a line for the file.
fn every_edit(text: &mut String, edits: &[Edit]) {
    line(
        text,
        "each edit: line:column–end of the replaced text, then the new text",
    );
    for (file, held) in by_file(edits) {
        line(text, &format!("  {file}"));
        for written in held
            .iter()
            .flat_map(|edit| written_lines(&place(edit), &edit.new_text))
        {
            line(text, &written);
        }
    }
}

fn place(edit: &Edit) -> String {
    let (start, end) = (edit.span.start(), edit.span.end());
    if end.line == start.line {
        format!("{start}–{}", end.column)
    } else {
        format!("{start}–{end}")
    }
}

/// The new text of one edit. A text of several lines stands behind `|`, so that no line of the
/// repository starts a line of the answer and reads as one of its own.
fn written_lines(span: &str, new_text: &str) -> Vec<String> {
    match new_text.lines().collect::<Vec<_>>().as_slice() {
        [] if new_text.is_empty() => vec![format!("    {span}  (removed)")],
        [one] if !new_text.contains(['\n', '\r']) => vec![format!("    {span}  {one}")],
        lines => std::iter::once(format!("    {span}  writes:"))
            .chain(lines.iter().map(|one| format!("      | {one}")))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use code_contract::Edit;

    use super::edit_lines;

    fn edit(file: &str, line: usize, new_text: &str) -> Edit {
        serde_json::from_value(serde_json::json!({
            "span": { "file": file, "start": { "line": line, "column": 5 }, "end": { "line": line, "column": 8 } },
            "newText": new_text,
        }))
        .expect("an edit")
    }

    fn text(edits: &[Edit]) -> String {
        let mut text = String::new();
        edit_lines(&mut text, edits);
        text
    }

    #[test]
    fn a_rename_says_the_new_name_once() {
        let edits = [
            edit("a.rs", 1, "new"),
            edit("a.rs", 9, "new"),
            edit("b.rs", 2, "new"),
        ];
        assert_eq!(
            text(&edits),
            "each edit writes new, at line:column of the old name\n  a.rs  1:5, 9:5\n  b.rs  2:5\n"
        );
    }

    #[test]
    fn edits_that_write_other_texts_keep_their_own() {
        let shown = text(&[edit("a.rs", 1, "new"), edit("a.rs", 9, "")]);
        assert!(shown.contains("1:5–8  new"), "{shown}");
        assert!(shown.contains("9:5–8  (removed)"), "{shown}");
    }

    #[test]
    fn a_change_of_a_thousand_places_is_counted_by_folder() {
        let mut edits: Vec<Edit> = (1..=700)
            .map(|line| edit("crates/one/src/lib.rs", line, "new"))
            .collect();
        edits.extend((1..=300).map(|file| edit(&format!("crates/two/src/deep{file}/mod.rs"), 1, "new")));
        edits.push(edit("top.rs", 1, "new"));
        assert_eq!(
            text(&edits),
            "edits by folder, each writing new; --json lists every place\n  ./  1 edit in 1 file\n  crates/one/src/  700 edits in 1 file\n  crates/two/src/  300 edits in 300 files\n"
        );
    }
}
