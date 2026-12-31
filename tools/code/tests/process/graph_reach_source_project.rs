use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use crate::asking::{command, list, path_with_tsrs};
use crate::keys::make_fixture;

fn configured_project(root: &Path, rust_files: &[&str]) {
    let rustc = Path::new(env!("CARGO")).with_file_name("rustc");
    let discovered = Command::new(rustc)
        .args(["--print", "sysroot"])
        .output()
        .expect("query rustc sysroot");
    assert!(discovered.status.success(), "{discovered:?}");
    let sysroot = std::str::from_utf8(&discovered.stdout)
        .expect("sysroot text")
        .trim();
    let library = Path::new(sysroot).join("lib/rustlib/src/rust/library");
    let project = json!({
        "sysroot": sysroot,
        "sysroot_src": library,
        "sysroot_project": {"crates": [{
            "display_name": "core", "root_module": library.join("core/src/lib.rs"), "edition": "2024", "deps": []
        }]},
        "crates": [{
            "display_name": "constructs", "root_module": root.join("src/lib.rs"), "edition": "2024", "deps": [],
            "is_workspace_member": true, "build": {
                "label": "constructs", "build_file": root.join("Cargo.toml"), "target_kind": "lib"
            }
        }],
        "code_cargo_inventory": cargo_inventory(root, rust_files)
    });
    std::fs::write(root.join("rust-project.json"), project.to_string()).expect("a configured project");
}

fn cargo_inventory(root: &Path, rust_files: &[&str]) -> Value {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--offline", "--locked"])
        .current_dir(root)
        .output()
        .expect("prepare an independent Cargo target inventory");
    assert!(output.status.success(), "{output:?}");
    let metadata: Value = serde_json::from_slice(&output.stdout).expect("Cargo metadata");
    let manifests: BTreeMap<_, _> = ["Cargo.toml", "Cargo.lock"]
        .into_iter()
        .map(|file| {
            (
                file,
                std::fs::read_to_string(root.join(file)).expect("manifest input"),
            )
        })
        .collect();
    json!({"cargo_version": "test", "manifests": manifests, "rust_files": rust_files, "metadata": metadata})
}

fn cargo_sentinel() -> (tempfile::TempDir, OsString) {
    let tools = tempfile::tempdir().expect("a tool directory");
    let cargo = tools.path().join("cargo");
    std::fs::write(
        &cargo,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$CODE_BELT_PROBE_CARGO_CALLS\"\nexit 97\n",
    )
    .expect("a Cargo refusal sentinel");
    std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).expect("make the sentinel executable");
    let search = path_with_tsrs();
    let path = std::env::join_paths(std::iter::once(tools.path().to_path_buf()).chain(std::env::split_paths(&search)))
        .expect("test search path");
    (tools, path)
}

fn reach(root: &Path, path: &OsString, log: &Path, target: [&str; 2]) -> (Option<i32>, Value) {
    let output = command()
        .current_dir(root)
        .env("PATH", path)
        .env("CODE_BELT_PROBE_CARGO_CALLS", log)
        .args(["reach", "--depth", "direct", "--json"])
        .args(target)
        .output()
        .expect("run Code Belt");
    let answer = serde_json::from_slice(&output.stdout).expect("a reach outcome");
    assert!(
        !log.exists(),
        "Cargo was invoked: {}",
        std::fs::read_to_string(log).unwrap_or_else(|error| error.to_string())
    );
    (output.status.code(), answer)
}

fn incomplete_file_reach(root: &Path) -> Value {
    let (tools, path) = cargo_sentinel();
    let (status, answer) = reach(
        root,
        &path,
        &tools.path().join("invoked"),
        ["--file", "src/shapes.rs"],
    );
    assert_eq!(status, Some(2), "{answer}");
    answer
}

const RUST_FILES: &[&str] = &["src/greet.rs", "src/lib.rs", "src/shapes.rs"];

#[test]
fn a_configured_rust_project_answers_direct_symbol_and_file_reach_without_cargo() {
    let root = make_fixture("rust-constructs");
    configured_project(root.path(), RUST_FILES);
    let (tools, path) = cargo_sentinel();
    let log = tools.path().join("invoked");
    for target in [
        ["--symbol", "src/shapes.rs#area"],
        ["--file", "src/shapes.rs"],
    ] {
        let (status, answer) = reach(root.path(), &path, &log, target);
        assert_eq!(status, Some(0), "{answer}");
        assert_eq!(answer["kind"], "answered");
        assert!(answer["value"]["closure"].is_object(), "{answer}");
        assert!(
            list(&answer["value"]["reached"])
                .iter()
                .any(|entry| entry["via"]["at"]["file"] == "src/lib.rs"),
            "{answer}"
        );
    }
}

#[test]
fn cargo_targets_left_out_of_the_configured_project_keep_reach_incomplete() {
    let root = make_fixture("rust-constructs");
    std::fs::create_dir(root.path().join("tests")).expect("test folder");
    let omitted = "tests/omitted.rs";
    std::fs::write(
        root.path().join(omitted),
        "#[test] fn still_in_cargo() {}\n",
    )
    .expect("test target");
    let files: Vec<_> = RUST_FILES.iter().copied().chain([omitted]).collect();
    configured_project(root.path(), &files);
    let answer = incomplete_file_reach(root.path());
    assert!(
        list(&answer["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["file"] == omitted),
        "{answer}"
    );
    assert!(
        list(&answer["value"]["reached"])
            .iter()
            .any(|entry| entry["via"]["at"]["file"] == "src/lib.rs"),
        "{answer}"
    );
}

#[test]
fn a_missing_generated_source_receipt_names_the_include_without_invoking_cargo() {
    let root = make_fixture("rust-constructs");
    let file = "src/greet.rs";
    let mut text = std::fs::read_to_string(root.path().join(file)).expect("source text");
    text.push_str("\ninclude!(concat!(env!(\"OUT_DIR\"), \"/generated.rs\"));\n");
    std::fs::write(root.path().join(file), text).expect("source uses a generated input");
    configured_project(root.path(), RUST_FILES);
    let answer = incomplete_file_reach(root.path());
    assert!(
        list(&answer["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["file"] == file
                && gap["reason"]
                    .as_str()
                    .is_some_and(|reason| reason.contains("generated-input receipt"))
                && !list(&gap["at"]).is_empty()),
        "{answer}"
    );
}

#[test]
fn a_configured_binary_dependency_keeps_its_process_tests_unresolved() {
    let root = make_fixture("rust-constructs");
    std::fs::write(
        root.path().join("src/main.rs"),
        "fn main() { let _ = carto_rust_constructs::shapes::area(2); }\n",
    )
    .expect("binary root");
    std::fs::create_dir(root.path().join("tests")).expect("test folder");
    std::fs::write(
        root.path().join("tests/launch.rs"),
        "#[test] fn launches() { std::process::Command::new(env!(\"CARGO_BIN_EXE_carto-rust-constructs\")).status().unwrap(); }\n",
    )
    .expect("process test");
    let files: Vec<_> = RUST_FILES
        .iter()
        .copied()
        .chain(["src/main.rs", "tests/launch.rs"])
        .collect();
    configured_project(root.path(), &files);
    let path = root.path().join("rust-project.json");
    let mut project: Value = serde_json::from_slice(&std::fs::read(&path).expect("project bytes")).expect("project");
    let crates = project["crates"].as_array_mut().expect("configured crates");
    for (file, kind) in [("src/main.rs", "bin"), ("tests/launch.rs", "test")] {
        crates.push(json!({
            "display_name": kind, "root_module": root.path().join(file), "edition": "2024",
            "deps": [{"crate": 0, "name": "carto_rust_constructs"}], "is_workspace_member": true,
            "build": {"label": kind, "build_file": root.path().join("Cargo.toml"), "target_kind": kind}
        }));
    }
    std::fs::write(path, project.to_string()).expect("complete project");
    let found = incomplete_file_reach(root.path());
    assert!(found["value"]["closure"].is_null(), "{found}");
    assert_eq!(
        found["coverage"]["gaps"],
        json!([{
            "kind": "no_verdict", "file": "tests/launch.rs", "at": [],
            "reason": "process launch evidence is missing for Cargo target launch in Cargo.toml after the change"
        }]),
        "{found}"
    );
}
