use std::path::Path;

use code_contract::WorkspacePath;
use lsp_types::{Position, Range, TextEdit};

use super::{is_component, placed, reads_whole};
use crate::provider::Failure;

fn file(name: &str) -> WorkspacePath {
    WorkspacePath::parse(name).expect("a workspace file")
}

fn edit(line: u32, start: u32, end: u32, new_text: &str) -> TextEdit {
    TextEdit {
        range: Range { start: Position { line, character: start }, end: Position { line, character: end } },
        new_text: new_text.to_owned(),
    }
}

const HEADER: &str = "---\nimport { stripBase } from \"@/utils/withBase\";\n---\n<a>{stripBase(path)}</a>\n";

#[expect(
    clippy::unnecessary_wraps,
    reason = "it stands in for the reader whose type the answer is placed with"
)]
fn read(_: &WorkspacePath) -> Result<String, Failure> {
    Ok(HEADER.to_owned())
}

#[test]
fn an_edit_that_replaces_the_old_name_is_placed_in_its_component_file() {
    let root = Path::new("/w");
    let edits = vec![(
        "/w/src/Header.astro".to_owned(),
        vec![
            edit(1, 9, 18, "stripBasePath"),
            edit(3, 4, 13, "stripBasePath"),
        ],
    )];
    let placed = placed(root, edits, &read, &|_, old| old == "stripBase").unwrap_or_else(|_| panic!("placed"));
    let header = placed
        .get(&file("src/Header.astro"))
        .expect("the component file");
    assert_eq!(header.len(), 2);
    assert!(
        header
            .iter()
            .all(|replacement| replacement.new_text == "stripBasePath")
    );
}

#[test]
fn one_edit_that_replaces_other_text_fails_the_whole_answer() {
    let root = Path::new("/w");
    // The second edit is one column off: it would replace `<a>{s`, not the name.
    let edits = vec![(
        "/w/src/Header.astro".to_owned(),
        vec![
            edit(1, 9, 18, "stripBasePath"),
            edit(3, 0, 9, "stripBasePath"),
        ],
    )];
    let Err(Failure::Refused(refusal)) = placed(root, edits, &read, &|_, old| old == "stripBase") else {
        panic!("a misplaced edit must fail the answer");
    };
    assert!(
        format!("{refusal:?}").contains("src/Header.astro:4:1"),
        "{refusal:?}"
    );
}

#[test]
fn an_edit_outside_the_workspace_fails_the_whole_answer() {
    let edits = vec![(
        "/elsewhere/a.ts".to_owned(),
        vec![edit(1, 9, 18, "stripBasePath")],
    )];
    assert!(placed(Path::new("/w"), edits, &read, &|_, _| true).is_err());
}

#[test]
fn vue_and_astro_files_are_read_whole_and_mdx_prose_is_not() {
    assert!(is_component(&file("src/App.vue")));
    assert!(is_component(&file("src/pages/index.astro")));
    assert!(is_component(&file("docs/guide.mdx")));
    assert!(!is_component(&file("src/a.ts")));
    assert!(!is_component(&file("docs/guide.md")));
    assert!(reads_whole(&file("src/App.vue")));
    assert!(reads_whole(&file("src/pages/index.astro")));
    assert!(!reads_whole(&file("docs/guide.mdx")));
}
