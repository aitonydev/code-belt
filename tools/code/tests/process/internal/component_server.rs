use std::fs;
use std::time::Duration;

use code_contract::WorkspacePath;
use lsp_types::Position;

use super::{ComponentServer, Edits};
use crate::provider::Failure;
use crate::session::Budget;

const BOUND: Duration = Duration::from_secs(60);

fn file(name: &str) -> WorkspacePath {
    WorkspacePath::parse(name).expect("a workspace file")
}

/// A page that uses `slug` in its script, in an attribute and in a child expression of an element
/// inside a callback, which is where a page parsed as plain TypeScript loses the use.
fn project() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a workspace");
    let write = |name: &str, text: &str| {
        let path = root.path().join(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        fs::write(path, text).expect("a file");
    };
    write(
        "tsconfig.json",
        r#"{ "compilerOptions": { "strict": true, "target": "esnext", "module": "esnext", "moduleResolution": "bundler" }, "include": ["src"] }"#,
    );
    write(
        "src/slug.ts",
        "export const slug = (text: string): string => text.trim();\n",
    );
    write(
        "src/page.astro",
        "---\nimport { slug } from \"./slug\";\nconst tags = [\"a\"];\n---\n<ul>\n  {tags.map(tag => <li title={slug(tag)}>{slug(tag)}</li>)}\n</ul>\n",
    );
    root
}

fn renamed(root: &std::path::Path, components: &[&WorkspacePath]) -> Result<Edits, Failure> {
    let slug = file("src/slug.ts");
    let read = |name: &WorkspacePath| Ok(fs::read_to_string(root.join(name.as_str())).expect("a workspace file"));
    let mut server = ComponentServer::start(root, Budget::after(BOUND)).expect("the pinned component server");
    let stop = || false;
    let answer = server.open(&slug, components, &stop).and_then(|()| {
        server.rename(
            (&slug, Position { line: 0, character: 13 }),
            ("slug", "slugify"),
            &read,
            &stop,
        )
    });
    drop(server.end(Budget::after(BOUND)));
    answer
}

#[test]
#[ignore = "requires the pinned component server bundle in CODE_BELT_COMPONENTS_DIR"]
fn a_rename_reaches_every_use_in_an_astro_page_that_the_client_opened_first() {
    let root = project();
    let page = file("src/page.astro");
    let Ok(edits) = renamed(root.path(), &[&page]) else {
        panic!("the server renamed nothing")
    };
    let in_page = edits.get(&page).expect("edits in the page");
    // The import, the attribute and the child expression.
    assert_eq!(in_page.len(), 3, "the page holds {} edits", in_page.len());
    assert!(edits.contains_key(&file("src/slug.ts")));
}

#[test]
#[ignore = "requires the pinned component server bundle in CODE_BELT_COMPONENTS_DIR"]
fn a_selection_is_extracted_with_the_indentation_of_its_file() {
    let root = tempfile::tempdir().expect("a workspace");
    let text = "function area(width) {\n  if (width) {\n    return width * 2;\n  }\n}\n";
    fs::write(root.path().join("area.js"), text).expect("the file");
    let area = file("area.js");
    let range = lsp_types::Range { start: Position { line: 2, character: 11 }, end: Position { line: 2, character: 20 } };
    let stop = || false;
    let mut server = ComponentServer::start(root.path(), Budget::after(BOUND)).expect("the pinned component server");
    let offered = server
        .open_to_edit(&area, text, &stop)
        .and_then(|()| server.refactorings(&area, range, &stop))
        .unwrap_or_else(|_| panic!("the refactorings of the selection"));
    let constant = offered
        .iter()
        .find(|offered| offered.title == "Extract to constant in enclosing scope")
        .expect("the extraction of a constant");
    let read = |_: &WorkspacePath| Ok(text.to_owned());
    let edits = server.refactor((&area, range), &constant.name(), &read, &stop);
    drop(server.end(Budget::after(BOUND)));
    let texts: Vec<String> = edits
        .unwrap_or_else(|_| panic!("the edits of the extraction"))
        .remove(&area)
        .expect("edits in the file")
        .into_iter()
        .map(|edit| edit.new_text)
        .collect();
    assert_eq!(texts, ["    const newLocal = width * 2;\n", "newLocal"]);
}
