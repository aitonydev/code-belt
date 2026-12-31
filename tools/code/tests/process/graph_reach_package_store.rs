//! The package store is not a workspace module. A `node_modules` that links to a folder outside the
//! workspace, as a worktree's does, is therefore no gap of a reach answer.

use crate::graph::{answer, gaps_of_kind};
use crate::keys::make_fixture;

#[test]
fn a_package_store_linked_outside_the_workspace_is_no_gap() {
    let root = make_fixture("rust-constructs");
    let store = tempfile::tempdir().expect("a folder outside the workspace");
    std::fs::create_dir_all(store.path().join("valibot")).expect("a package");
    std::fs::write(
        store.path().join("valibot/index.ts"),
        "export const schema = 1;\n",
    )
    .expect("a package file");
    std::os::unix::fs::symlink(store.path(), root.path().join("node_modules")).expect("a link");
    // A TypeScript file that imports the package by name makes the module graph read the store.
    std::fs::write(
        root.path().join("app.ts"),
        "import { schema } from \"valibot\";\nexport const value = schema;\n",
    )
    .expect("a TypeScript file");
    let found = answer(
        root.path(),
        &["reach", "--file", "src/shapes.rs", "--json"],
        0,
    );
    assert_eq!(found["kind"], "answered");
    assert_eq!(gaps_of_kind(&found, "unreadable_file"), 0, "{found}");
}
