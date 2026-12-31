//! Whether a file that no provider reads could name a file of the workspace.

use super::*;

#[test]
fn a_ruby_file_is_named_by_its_constant_so_an_unread_file_without_its_stem_keeps_its_gap() {
    let root = tempfile::tempdir().expect("a folder");
    std::fs::write(root.path().join("notes.txt"), "nothing here spells it\n").expect("a file");
    let path = |file: &str| WorkspacePath::parse(file).expect("a workspace path");
    let may_name = |target: &str| {
        let gap = Gap::UnreadLanguage { file: path("notes.txt"), language: "text".to_owned() };
        Naming::new(root.path(), &path(target), &|| false).may_name(&gap)
    };
    assert!(may_name("app/models/html_scrubber.rb"));
    assert!(!may_name("src/html_scrubber.ts"));
}

#[test]
fn an_import_that_does_not_resolve_names_a_file_only_when_its_path_could_be_the_files() {
    let root = tempfile::tempdir().expect("a folder");
    let path = |file: &str| WorkspacePath::parse(file).expect("a workspace path");
    let may_name = |target: &str, importer: &str, specifier: &str| {
        let gap = Gap::UnresolvedImport { file: path(importer), at: Vec::new(), specifier: specifier.to_owned() };
        Naming::new(root.path(), &path(target), &|| false).may_name(&gap)
    };
    let cases = [
        (
            "app/utils.ts",
            "eslint.config.mjs",
            "./.nuxt/eslint.config.mjs",
            false,
        ),
        ("app/utils.ts", "server/api.ts", "~/types", false),
        ("app/utils.ts", "server/api.ts", "../lib/utils", false),
        ("app/utils.ts", "app/api.ts", "./utils-extra", false),
        ("app/index.ts", "server/api.ts", "~/types", false),
        ("app/utils.ts", "server/api.ts", "../app/utils", true),
        ("app/utils.ts", "server/api.ts", "../app/utils.js", true),
        ("app/utils.ts", "server/api.ts", "../app", true),
        ("app/utils.ts", "server/api.ts", "../../outside", true),
        ("app/index.ts", "server/api.ts", "../app/index.js", true),
        ("app/utils.ts", "server/api.ts", "~/utils", true),
        ("app/index.ts", "server/api.ts", "~/app", true),
        ("app/index.ts", "server/api.ts", "~/app/index", true),
        ("app/utils.ts", "server/api.ts", "#imports", true),
        (
            "app/utils.ts",
            "server/api.ts",
            "<computed module name>",
            true,
        ),
    ];
    for (target, importer, specifier, expected) in cases {
        assert_eq!(
            may_name(target, importer, specifier),
            expected,
            "{importer} imports {specifier}, target {target}"
        );
    }
}

#[test]
fn a_gap_of_a_document_names_only_a_file_whose_stem_the_document_spells() {
    let root = tempfile::tempdir().expect("a folder");
    std::fs::write(
        root.path().join("notes.md"),
        "[see](/guide/Table%20One) and [more](/guide/parser)\n",
    )
    .expect("a file");
    std::fs::write(root.path().join("plain.md"), "[more](/guide/parser)\n").expect("a file");
    std::fs::write(root.path().join("code.ts"), "nothing\n").expect("a file");
    let path = |file: &str| WorkspacePath::parse(file).expect("a workspace path");
    let may_name = |target: &str, document: &str| {
        let gap = Gap::NoVerdict { missing_target: None, file: path(document), at: Vec::new(), reason: "unread".to_owned() };
        Naming::new(root.path(), &path(target), &|| false).may_name(&gap)
    };
    assert!(may_name("src/parser.ts", "plain.md"));
    assert!(may_name("src/parser/index.ts", "plain.md"));
    assert!(!may_name("src/orphan.ts", "plain.md"));
    // An escape could spell any name.
    assert!(may_name("src/orphan.ts", "notes.md"));
    // A gap in a file of code is not a gap of a document.
    assert!(may_name("src/orphan.ts", "code.ts"));
    // A document that cannot be read may hold anything.
    assert!(may_name("src/orphan.ts", "absent.md"));
}
