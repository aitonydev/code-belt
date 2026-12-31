//! A Go or Java file is reached through what it declares. These cases hold whether or not the
//! language server is installed: each is a use or a gap that no reference answer removes.

use serde_json::Value;

use crate::asking::code;

fn can_delete(root: &std::path::Path, file: &str) -> (Option<i32>, Value) {
    let output = code(root, &["can-delete", file, "--json"]);
    let value = serde_json::from_slice(&output.stdout).expect("a JSON answer");
    (output.status.code(), value)
}

fn workspace(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a workspace");
    for (file, text) in files {
        let path = root.path().join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(path, text).expect("the file");
    }
    root
}

fn gap_reasons(value: &Value) -> Vec<String> {
    value["coverage"]["gaps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|gap| gap["reason"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn a_class_that_a_service_file_names_is_never_judged_deletable() {
    let root = workspace(&[
        (
            "src/main/java/org/example/Registry.java",
            "package org.example;\n\npublic class Registry {}\n",
        ),
        (
            "src/main/resources/META-INF/services/org.example.spi.Extension",
            "org.example.Registry\n",
        ),
    ]);
    let (code, value) = can_delete(root.path(), "src/main/java/org/example/Registry.java");
    assert_ne!(code, Some(0), "{value}");
    assert!(
        gap_reasons(&value)
            .iter()
            .any(|reason| reason.contains("org.example.Registry")),
        "{value}"
    );
}

const REGISTRY: &str = "src/main/java/org/example/Registry.java";
const RESOURCE: &str = "src/main/resources/registry.properties";

fn registry_resource(bytes: &[u8]) -> tempfile::TempDir {
    let root = workspace(&[
        (
            REGISTRY,
            "package org.example;\n\npublic class Registry {}\n",
        ),
        (RESOURCE, ""),
    ]);
    std::fs::write(root.path().join(RESOURCE), bytes).expect("the resource");
    root
}

fn assert_resource_gap(root: &std::path::Path, reason: &str) {
    let (exit, answer) = can_delete(root, REGISTRY);
    assert_eq!(exit, Some(2), "{answer}");
    assert!(
        crate::asking::list(&answer["coverage"]["gaps"])
            .iter()
            .any(|gap| { gap["file"] == RESOURCE && crate::asking::text(&gap["reason"]).contains(reason) }),
        "{answer}"
    );
}

#[test]
fn a_non_utf8_properties_file_keeps_the_java_file_deletion_undecided() {
    let root = registry_resource(b"# Caf\xe9\nclass=org.example.Registry\n");
    assert_resource_gap(root.path(), "UTF-8");
}

#[cfg(unix)]
#[test]
fn an_unreadable_resource_keeps_the_java_file_deletion_undecided() {
    use std::os::unix::fs::PermissionsExt;

    let root = registry_resource(b"class=org.example.Registry\n");
    let path = root.path().join(RESOURCE);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).expect("make the resource unreadable");
    let denied = std::fs::read(&path).expect_err("the resource is unreadable");
    assert_eq!(denied.kind(), std::io::ErrorKind::PermissionDenied);
    assert_resource_gap(root.path(), &denied.to_string());
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_is_unread_only_when_it_leads_outside_the_workspace() {
    use std::os::unix::fs::symlink;

    let root = registry_resource(b"# no class here\n");
    let before = can_delete(root.path(), REGISTRY);
    symlink("src/main/resources", root.path().join("inside")).expect("a link to a folder of the workspace");
    assert_eq!(can_delete(root.path(), REGISTRY), before);

    let elsewhere = tempfile::tempdir().expect("a folder outside the workspace");
    symlink(elsewhere.path(), root.path().join("outside")).expect("a link that leads outside");
    let (exit, answer) = can_delete(root.path(), REGISTRY);
    assert_eq!(exit, Some(2), "{answer}");
    assert!(
        crate::asking::list(&answer["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["file"] == "outside"),
        "{answer}"
    );
}

#[test]
fn binary_data_does_not_count_as_an_unread_resource() {
    let root = registry_resource(b"# no class here\n");
    let before = can_delete(root.path(), REGISTRY);
    std::fs::write(root.path().join("asset.bin"), b"\0org.example.Registry\xff").expect("binary asset");
    assert_eq!(can_delete(root.path(), REGISTRY), before);
}

#[test]
fn the_last_source_file_of_a_go_package_is_never_judged_deletable() {
    let root = workspace(&[
        ("go.mod", "module example.com/app\n\ngo 1.22\n"),
        ("lonely/only.go", "package lonely\n"),
    ]);
    let (code, value) = can_delete(root.path(), "lonely/only.go");
    assert_ne!(code, Some(0), "{value}");
    assert!(
        gap_reasons(&value)
            .iter()
            .any(|reason| reason.contains("last source file")),
        "{value}"
    );
}

#[test]
fn a_go_main_is_a_use_by_the_runtime() {
    let root = workspace(&[
        ("go.mod", "module example.com/app\n\ngo 1.22\n"),
        ("main.go", "package main\n\nfunc main() {}\n"),
        ("flags.go", "package main\n"),
    ]);
    let (code, value) = can_delete(root.path(), "main.go");
    assert_eq!(code, Some(1), "{value}");
    assert_eq!(
        value["value"]["frameworkUses"][0]["framework"], "go",
        "{value}"
    );
}
