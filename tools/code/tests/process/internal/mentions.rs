use code_contract::{Mentions, Position};

use super::{Spelled, mentions};
use crate::matching_process::write;
use crate::provider::Language;
use crate::workspace::scan;

/// The mentions of `oldName` in a TypeScript workspace, as `file:lines`.
fn left(root: &std::path::Path, edited: impl Fn(&str, Position) -> bool + Sync) -> Vec<String> {
    let (scan, _) = scan(root, "oldName", None, Language::TypeScript).expect("a scan");
    let spelled = Spelled { name: "oldName", language: Language::TypeScript };
    mentions(root, spelled, &scan.candidates, |file, at| {
        edited(file.as_str(), at)
    })
    .into_iter()
    .flat_map(|left| match left {
        Mentions::Listed { files } => files,
        Mentions::Counted { lines } => panic!("{lines} lines are too few to be counted alone"),
    })
    .map(|held| {
        format!(
            "{}:{}",
            held.file,
            held.lines
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
    })
    .collect()
}

#[test]
fn a_rename_leaves_the_words_outside_its_code_and_every_word_of_another_file() {
    let root = tempfile::tempdir().expect("a workspace");
    let root = root.path();
    write(
        root,
        "src/a.ts",
        "// oldName and oldName again\nexport const oldName = 1;\nexport const text = \"oldName\";\nexport const oldNames = 2;\n",
    );
    write(
        root,
        "src/b.ts",
        "import { oldName } from \"./a\";\nexport const two = oldName;\n",
    );
    write(
        root,
        "README.md",
        "Call `oldName`.\n\nNot oldNames or my_oldName.\n",
    );
    write(root, "config.json", "{ \"hook\": \"oldName\" }\n");
    write(root, "tool.py", "oldName()\n");
    write(root, "image.bin", "");
    std::fs::write(root.join("image.bin"), b"\xff\xfeoldName").expect("bytes");
    write(root, ".gitignore", "dist\n");
    write(root, "dist/a.js", "oldName\n");

    assert_eq!(
        left(root, |_, _| false),
        ["README.md:1", "config.json:1", "src/a.ts:1,3", "tool.py:1"]
    );
    let in_document = |file: &str, _: Position| file == "README.md";
    assert_eq!(
        left(root, in_document),
        ["config.json:1", "src/a.ts:1,3", "tool.py:1"]
    );
}

#[test]
fn a_common_word_is_counted_and_not_listed() {
    let root = tempfile::tempdir().expect("a workspace");
    write(root.path(), "src/a.ts", "export const oldName = 1;\n");
    write(root.path(), "words.txt", &"oldName\n".repeat(201));
    let (scan, _) = scan(root.path(), "oldName", None, Language::TypeScript).expect("a scan");
    let spelled = Spelled { name: "oldName", language: Language::TypeScript };
    let left = mentions(root.path(), spelled, &scan.candidates, |_, _| false).expect("mentions");
    assert!(
        matches!(left, Mentions::Counted { lines } if lines.get() == 201),
        "{left:?}"
    );
    let none = mentions(root.path(), spelled, &scan.candidates, |_, _| true);
    assert_eq!(none, None);
}

#[test]
fn an_edited_word_does_not_hide_the_next_word_on_the_same_line() {
    let root = tempfile::tempdir().expect("a workspace");
    write(
        root.path(),
        "notes.md",
        "βoldName oldNameβ $oldName oldName_\r\n\n🔎 oldName oldName\r\noldName\r\n",
    );
    let edited = |_: &str, at: Position| at.column.get() == 3;
    assert_eq!(left(root.path(), edited), ["notes.md:3,4"]);
    let last = |_: &str, at: Position| at.line.get() == 3 && at.column.get() == 11;
    assert_eq!(left(root.path(), last), ["notes.md:3,4"]);
    let both = |file: &str, at| edited(file, at) || last(file, at);
    assert_eq!(left(root.path(), both), ["notes.md:4"]);
}
