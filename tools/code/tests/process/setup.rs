//! `setup` writes one marked text to `AGENTS.md`, only when asked.

use std::path::Path;

use serde_json::Value;

fn setup(root: &Path, words: &[&str]) -> Value {
    let output = crate::asking::command()
        .arg("setup")
        .args(words)
        .args(["--json", "--workspace"])
        .arg(root)
        .output()
        .expect("run code-belt setup");
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("a typed answer")
}

#[test]
fn setup_names_the_languages_and_writes_the_guidance_only_when_asked() {
    let root = tempfile::tempdir().expect("a workspace");
    let at = |name: &str| root.path().join(name);
    std::fs::write(at("main.go"), "package main\n").expect("a Go file");
    std::fs::write(at("AGENTS.md"), "# Mine\n").expect("the project's own guidance");

    let shown = setup(root.path(), &[]);
    let languages = shown["value"]["languages"]
        .as_array()
        .expect("the languages");
    assert_eq!(languages.len(), 1, "{shown}");
    assert_eq!(languages[0]["language"], "go");
    let guidance = &shown["value"]["guidance"];
    assert_eq!(guidance["state"], "absent");
    assert_eq!(guidance["notImportedBy"], serde_json::json!(["CLAUDE.md"]));
    std::fs::write(at("CLAUDE.md"), "@AGENTS.md\n").expect("a file that imports the guidance");
    let read = || std::fs::read_to_string(at("AGENTS.md")).expect("the guidance");
    assert_eq!(read(), "# Mine\n");

    let written = setup(root.path(), &["--apply"]);
    assert_eq!(written["value"]["guidance"]["state"], "written");
    assert_eq!(
        written["value"]["guidance"]["notImportedBy"],
        serde_json::json!([])
    );
    let text = guidance["text"].as_str().expect("the text");
    assert_eq!(read(), format!("# Mine\n\n{text}"));

    assert_eq!(
        setup(root.path(), &["--apply"])["value"]["guidance"]["state"],
        "current"
    );
    assert_eq!(read(), format!("# Mine\n\n{text}"));
}

#[test]
fn a_linked_guidance_file_is_refused_and_left_alone() {
    let (root, other) = (
        tempfile::tempdir().expect("a workspace"),
        tempfile::tempdir().expect("another folder"),
    );
    let outside = other.path().join("AGENTS.md");
    std::fs::write(&outside, "shared\n").expect("a file outside");
    std::os::unix::fs::symlink(&outside, root.path().join("AGENTS.md")).expect("a link");
    let output = crate::asking::command()
        .args(["setup", "--apply", "--workspace"])
        .arg(root.path())
        .output()
        .expect("run code-belt setup");
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert_eq!(
        std::fs::read_to_string(outside).expect("the file"),
        "shared\n"
    );
}

#[test]
fn an_unreadable_guidance_reader_refuses_before_creating_or_modifying_the_target() {
    let root = tempfile::tempdir().expect("workspace");
    let target = root.path().join("AGENTS.md");
    std::fs::create_dir(root.path().join("CLAUDE.md")).expect("non-file reader");
    for before in [None, Some("# Existing guidance\n")] {
        if let Some(text) = before {
            std::fs::write(&target, text).expect("existing target");
        }
        let output = crate::asking::command()
            .args(["setup", "--apply", "--json", "--workspace"])
            .arg(root.path())
            .output()
            .expect("setup");
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        let result: Value = serde_json::from_slice(&output.stdout).expect("typed refusal");
        assert_eq!(result["refusal"]["kind"], "target_file_not_read");
        assert_eq!(
            target.try_exists().expect("target presence"),
            before.is_some()
        );
        if let Some(text) = before {
            assert_eq!(std::fs::read_to_string(&target).expect("target"), text);
        }
    }
}
