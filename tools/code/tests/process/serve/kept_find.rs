//! A search by name reads source alone, in a kept question as in a single one; a search by place
//! shares the provider that the keeper holds.

use std::io::Write;
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

use super::keeper::Keeper;
use super::support::{running_below, still_running, two_files};
use crate::graph::answer;

/// A crate that declares `Engine`, beside one TypeScript file.
fn rust_and_typescript() -> tempfile::TempDir {
    crate::keys::workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"rooms\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
            ),
            (
                "Cargo.lock",
                "version = 4\n\n[[package]]\nname = \"rooms\"\nversion = \"0.0.0\"\n",
            ),
            (
                "src/lib.rs",
                "pub struct Engine;\npub fn engine_room() {}\n",
            ),
            ("src/names.ts", "export const client = 2;\n"),
        ],
        false,
    )
}

#[test]
fn a_kept_name_search_and_its_typed_request_start_no_provider() {
    let root = rust_and_typescript();
    let expected = answer(
        root.path(),
        &["find", "Engine", "--sessions", "call", "--json"],
        0,
    );
    assert_eq!(expected["coverage"]["population"], 2);
    assert_eq!(expected["value"]["found"][0]["name"], json!(["Engine"]));
    let keeper = Keeper::new("1");
    let output = keeper
        .question(root.path(), &["find", "Engine"])
        .output()
        .expect("kept name search");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).expect("outcome"),
        expected
    );
    let mut child = keeper
        .question(root.path(), &["find", "--request", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("typed find");
    writeln!(
        child.stdin.take().expect("input"),
        "{}",
        json!({"kind":"name","name":["Engine"]})
    )
    .expect("send request");
    let output = child.wait_with_output().expect("typed find ends");
    assert_answer_then_stop(&keeper, root.path(), &[], &output, &expected);
}

#[test]
fn identifier_place_search_reuses_the_existing_kept_reference_provider() {
    let root = two_files();
    let expected = answer(
        root.path(),
        &["find", "--at", "src/main.ts:3:21", "--json"],
        0,
    );
    let keeper = Keeper::new("1");
    assert_eq!(keeper.ask(root.path())["kind"], "answered");
    let servers = providers_below(keeper.pid());
    assert_eq!(servers.len(), 1);
    let output = keeper
        .question(root.path(), &["find", "--at", "src/main.ts:3:21"])
        .output()
        .expect("kept identifier search");
    assert_answer_then_stop(&keeper, root.path(), &servers, &output, &expected);
}

/// The language servers below a keeper. A rust-analyzer also starts proc-macro servers, which
/// serve it and are not servers themselves, so they are not counted. The kernel truncates a
/// process name to 15 bytes, so the proc-macro server is named `rust-analyzer-p`.
fn providers_below(pid: u32) -> Vec<u32> {
    running_below(pid)
        .into_iter()
        .filter(|pid| {
            std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|name| name.trim_end() != "rust-analyzer-p")
        })
        .collect()
}

fn assert_answer_then_stop(keeper: &Keeper, root: &Path, servers: &[u32], output: &Output, expected: &Value) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        &serde_json::from_slice::<Value>(&output.stdout).expect("outcome"),
        expected
    );
    assert_eq!(providers_below(keeper.pid()), servers);
    let stop = keeper.stop(root).output().expect("stop the provider");
    keeper.terminate();
    assert!(stop.status.success(), "{stop:?}");
    assert_eq!(
        still_running(servers, Duration::from_secs(5)),
        Vec::<u32>::new()
    );
}
