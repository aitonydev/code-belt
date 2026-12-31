//! What keeps a report of Fallow, and what ends it: a file of the workspace, an installed package or
//! a generated file that is not as it was.

use std::fs;

use super::{Asked, Inputs, keep, printed};
use crate::graph::process::Exit;
use crate::matching_process::write;

/// A moment after every write of a test, in seconds since 1970.
fn later() -> i64 {
    ait_process::clock::wall_clock()
        .expect("a clock")
        .0
        .unix_seconds()
        + 60
}

#[test]
fn a_report_is_kept_until_something_that_fallow_can_read_changes() {
    let root = tempfile::tempdir().expect("a workspace");
    let root = root.path();
    write(root, ".gitignore", "dist\n.svelte-kit\n");
    write(root, "package.json", "{}");
    write(root, "src/a.ts", "export const a = 1;\n");
    write(root, "apps/web/package.json", "{}");
    write(root, "node_modules/next/package.json", "{}");
    write(root, "node_modules/@types/react/package.json", "{}");
    write(root, "apps/web/.svelte-kit/tsconfig.json", "{}");
    let asked: Asked = ("fallow".into(), root.to_owned(), vec!["list".to_owned()]);
    let inputs = || Inputs::of(root, later()).expect("the workspace can be read");
    let kept = || printed(&asked, &inputs()).is_some();
    let changes: [(&str, &dyn Fn()); 7] = [
        ("an edit", &|| {
            write(root, "src/a.ts", "export const a = 2;\n");
        }),
        ("a new file", &|| write(root, "src/b.ts", "")),
        ("a deleted file", &|| {
            fs::remove_file(root.join("src/b.ts")).expect("deleted");
        }),
        ("a new package", &|| {
            write(root, "node_modules/astro/package.json", "{}");
        }),
        ("a package that is installed again", &|| {
            fs::remove_dir_all(root.join("node_modules/@types/react")).expect("deleted");
            write(root, "node_modules/@types/react/package.json", "{}");
        }),
        ("a generated file", &|| {
            write(root, "apps/web/.svelte-kit/tsconfig.json", "{ }");
        }),
        ("a rule of Git", &|| write(root, ".gitignore", "dist\n")),
    ];
    for (change, apply) in changes {
        keep(
            asked.clone(),
            &inputs(),
            &Exit { success: true, stdout: b"{}".to_vec(), stderr: Vec::new() },
        );
        assert!(kept(), "nothing changed before {change}");
        apply();
        assert!(!kept(), "{change} ends the report");
    }
}

#[test]
fn a_report_of_a_file_written_a_moment_ago_is_not_kept() {
    let root = tempfile::tempdir().expect("a workspace");
    write(root.path(), "package.json", "{}");
    let now = later() - 60;
    let asked: Asked = ("fallow".into(), root.path().to_owned(), Vec::new());
    let inputs = Inputs::of(root.path(), now).expect("the workspace can be read");
    keep(
        asked.clone(),
        &inputs,
        &Exit { success: true, stdout: Vec::new(), stderr: Vec::new() },
    );
    assert!(printed(&asked, &inputs).is_none());
}
