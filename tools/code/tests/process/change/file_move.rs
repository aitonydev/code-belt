use std::fs;
use std::os::unix::fs::MetadataExt;

use serde_json::{Value, json};

use super::{apply_request, call, receipts};
use crate::serve::support::Server;

const FILES: [(&str, &str); 3] = [
    ("old.ts", "export const n = 1;\n"),
    ("barrel.ts", "export { n } from './old.js';\n"),
    ("use.ts", "export { n } from './barrel.js';\n"),
];

/// A TypeScript project of the three files of `FILES`, with the bytes and permission bits that each
/// file holds before a move.
struct Project {
    root: tempfile::TempDir,
    state: tempfile::TempDir,
    before: Vec<(String, Vec<u8>)>,
    modes: Vec<(String, u32)>,
}

fn project() -> Project {
    let root = tempfile::tempdir().expect("workspace");
    let state = tempfile::tempdir().expect("receipt state");
    fs::write(
        root.path().join("tsconfig.json"),
        r#"{"compilerOptions":{"strict":true,"noEmit":true,"module":"NodeNext","moduleResolution":"NodeNext"},"include":["*.ts"]}"#,
    )
    .expect("TypeScript project");
    for (file, contents) in FILES {
        fs::write(root.path().join(file), contents).expect("fixture file");
    }
    let before = FILES
        .iter()
        .map(|(file, _)| {
            (
                (*file).to_owned(),
                fs::read(root.path().join(file)).expect("bytes"),
            )
        })
        .collect();
    let modes = FILES
        .iter()
        .map(|(file, _)| {
            (
                (*file).to_owned(),
                fs::metadata(root.path().join(file))
                    .expect("metadata")
                    .mode()
                    & 0o7777,
            )
        })
        .collect();
    Project { root, state, before, modes }
}

fn apply_move(project: &Project) -> Value {
    let applied = call(
        project.root.path(),
        project.state.path(),
        &["change", "move", "old.ts", "new.ts", "--apply", "--json"],
        None,
        &[],
    );
    serde_json::from_slice(&applied.stdout).expect("JSON applied result")
}

#[test]
fn a_configless_import_is_rewritten_when_its_module_moves() {
    let root = tempfile::tempdir().expect("workspace");
    let state = tempfile::tempdir().expect("receipt state");
    fs::write(root.path().join("old.ts"), "export const n = 1;\n").expect("module");
    fs::write(
        root.path().join("use.ts"),
        "export { n } from './old.js';\n",
    )
    .expect("importer");
    let result = call(
        root.path(),
        state.path(),
        &["change", "move", "old.ts", "new.ts", "--apply", "--json"],
        None,
        &[],
    );
    let plan: Value = serde_json::from_slice(&result.stdout).expect("JSON move plan");
    assert_eq!(result.status.code(), Some(0), "{plan}");
    assert_eq!(plan["value"]["effected"], "applied", "{plan}");
    assert_eq!(
        plan["value"]["done"]["verification"]["kind"], "passed",
        "{plan}"
    );
    assert_eq!(
        plan["value"]["done"]["edits"],
        json!([{
            "span":{"file":"use.ts","start":{"line":1,"column":20},"end":{"line":1,"column":28}},
            "newText":"./new.js"
        }])
    );
    assert!(!root.path().join("old.ts").exists());
    assert_eq!(
        fs::read_to_string(root.path().join("new.ts")).expect("moved module"),
        "export const n = 1;\n"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("use.ts")).expect("updated importer"),
        "export { n } from './new.js';\n"
    );
}

#[test]
fn a_configless_commonjs_require_is_rewritten_when_its_module_moves() {
    let root = tempfile::tempdir().expect("workspace");
    let state = tempfile::tempdir().expect("receipt state");
    fs::write(root.path().join("old.js"), "module.exports = { n: 1 };\n").expect("module");
    fs::write(
        root.path().join("use.js"),
        "const { n } = require('./old');\nconsole.log(n);\n",
    )
    .expect("CommonJS importer");
    let result = call(
        root.path(),
        state.path(),
        &["change", "move", "old.js", "new.js", "--apply", "--json"],
        None,
        &[],
    );
    let applied: Value = serde_json::from_slice(&result.stdout).expect("JSON move result");
    assert_eq!(result.status.code(), Some(0), "{applied}");
    assert_eq!(applied["value"]["effected"], "applied", "{applied}");
    assert_eq!(
        applied["value"]["done"]["verification"]["kind"], "passed",
        "{applied}"
    );
    assert_eq!(
        applied["value"]["done"]["edits"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(
        fs::read_to_string(root.path().join("use.js")).expect("updated importer"),
        "const { n } = require('./new');\nconsole.log(n);\n"
    );
}

#[test]
fn a_move_preview_is_served_and_a_plan_without_its_source_digest_is_refused() {
    let project = project();
    let args = ["change", "move", "old.ts", "new.ts", "--json"];
    let result = call(project.root.path(), project.state.path(), &args, None, &[]);
    let plan: Value = serde_json::from_slice(&result.stdout).expect("JSON preview");
    assert_eq!(result.status.code(), Some(0), "{plan}");
    assert_eq!(plan["coverage"]["population"], 3);
    let intent = json!({"kind":"move","from":"old.ts","to":"new.ts"});
    assert_eq!(plan["value"]["plan"]["intent"], intent);
    assert_eq!(
        plan["value"]["plan"]["edits"],
        json!([{
            "span":{"file":"barrel.ts","start":{"line":1,"column":20},"end":{"line":1,"column":28}},
            "newText":"./new.js"
        }])
    );
    // A move can write, so a server serves its preview only when changes are allowed.
    let mut server = Server::start(project.root.path(), &["--allow-changes"]);
    let asked = server.ask(
        "tools/call",
        &json!({
            "name":"change-move", "arguments":{"from":"old.ts","to":"new.ts"}
        }),
    );
    assert_eq!(asked["result"]["structuredContent"], plan, "{asked}");
    let mut forged = plan["value"]["plan"].clone();
    forged["files"]
        .as_array_mut()
        .expect("files")
        .retain(|file| file["file"] != "old.ts");
    let (status, answer) = apply_request(
        project.root.path(),
        project.state.path(),
        &json!({"plan":forged}),
    );
    assert_eq!(status, Some(3), "{answer}");
    assert_eq!(answer["refusal"]["why"]["kind"], "malformed_plan");
    assert_eq!(
        answer["refusal"]["why"]["reason"],
        "the rename source old.ts has no listed prior digest"
    );
}

#[test]
fn a_move_is_applied_verified_and_its_importer_is_repaired() {
    let project = project();
    let applied = apply_move(&project);
    assert_eq!(applied["kind"], "answered", "{applied}");
    assert_eq!(applied["value"]["effected"], "applied", "{applied}");
    assert_eq!(applied["value"]["done"]["verification"]["kind"], "passed");
    assert!(!project.root.path().join("old.ts").exists());
    assert_eq!(
        fs::read_to_string(project.root.path().join("new.ts")).expect("moved source"),
        FILES[0].1
    );
    assert_eq!(
        fs::metadata(project.root.path().join("new.ts"))
            .expect("moved metadata")
            .mode()
            & 0o7777,
        project.modes[0].1
    );
    assert_eq!(
        fs::read_to_string(project.root.path().join("barrel.ts")).expect("repaired import"),
        "export { n } from './new.js';\n"
    );
    let receipt = applied["value"]["done"]["recovery"]["receipt"]
        .as_str()
        .expect("receipt id");
    assert!(
        receipts(project.state.path())
            .join(receipt)
            .join("manifest.json")
            .is_file()
    );
}

#[test]
fn an_applied_move_is_recovered_to_its_prior_bytes_and_modes() {
    let project = project();
    let applied = apply_move(&project);
    let receipt = applied["value"]["done"]["recovery"]["receipt"]
        .as_str()
        .expect("receipt id");

    let recovered = call(
        project.root.path(),
        project.state.path(),
        &["change", "recover", receipt, "--json"],
        None,
        &[],
    );
    assert_eq!(recovered.status.code(), Some(0));
    let recovered: Value = serde_json::from_slice(&recovered.stdout).expect("JSON recovery");
    assert_eq!(recovered["kind"], "answered", "{recovered}");
    for (file, contents) in &project.before {
        assert_eq!(
            fs::read(project.root.path().join(file)).expect("fixture file"),
            *contents
        );
    }
    for (file, mode) in &project.modes {
        assert_eq!(
            fs::metadata(project.root.path().join(file))
                .expect("restored metadata")
                .mode()
                & 0o7777,
            *mode
        );
    }
    assert!(!project.root.path().join("new.ts").exists());
    assert!(
        receipts(project.state.path())
            .join(receipt)
            .join("manifest.json")
            .is_file(),
        "a recovered receipt is kept"
    );
}

/// A project whose files name `src/old.ts` in every form of import, and by a string.
const FORMS: [(&str, &str); 7] = [
    // The nearest package file above the fixture would say what its files are.
    ("package.json", "{}"),
    (
        "tsconfig.json",
        r#"{"compilerOptions":{"strict":true,"noEmit":true,"module":"NodeNext","moduleResolution":"NodeNext","baseUrl":".","paths":{"@/*":["./src/*"]}},"include":["src/**/*.ts"]}"#,
    ),
    (
        "src/old.ts",
        "export type Value = number;\nexport const value: Value = 1;\n",
    ),
    (
        "src/alias.ts",
        "import { value } from '@/old';\nexport const a = value;\n",
    ),
    (
        "src/types.ts",
        "import type { Value } from './old.js';\nexport type Later = import('./old.js').Value | Value;\n",
    ),
    (
        "src/use.ts",
        "import { value } from './old.js';\nexport const same = './old.js';\nexport const b = value;\n",
    ),
    (
        "src/sub/deep.ts",
        "import { value } from '../old.js';\nexport const c = value;\n",
    ),
];

/// Each importer of `FORMS` after the move: every import names `new`, and the string is unchanged.
const REPAIRED: [(&str, &str); 4] = [
    (
        "src/alias.ts",
        "import { value } from '@/new';\nexport const a = value;\n",
    ),
    (
        "src/types.ts",
        "import type { Value } from './new.js';\nexport type Later = import('./new.js').Value | Value;\n",
    ),
    (
        "src/use.ts",
        "import { value } from './new.js';\nexport const same = './old.js';\nexport const b = value;\n",
    ),
    (
        "src/sub/deep.ts",
        "import { value } from '../new.js';\nexport const c = value;\n",
    ),
];

#[test]
fn tsrs_repairs_every_form_of_import_of_a_moved_file_and_a_string_is_left_alone() {
    let root = tempfile::tempdir().expect("workspace");
    let state = tempfile::tempdir().expect("receipt state");
    fs::create_dir_all(root.path().join("src/sub")).expect("source folders");
    for (file, contents) in FORMS {
        fs::write(root.path().join(file), contents).expect("fixture file");
    }
    let args = [
        "change",
        "move",
        "src/old.ts",
        "src/new.ts",
        "--apply",
        "--json",
    ];
    applied_and_verified(root.path(), state.path(), &args);
    for (file, repaired) in REPAIRED {
        assert_eq!(
            fs::read_to_string(root.path().join(file)).expect("a source"),
            repaired,
            "{file}"
        );
    }
}

/// Applies a change and requires that it is answered and verified.
fn applied_and_verified(root: &std::path::Path, state: &std::path::Path, args: &[&str]) -> Value {
    let applied = call(root, state, args, None, &[]);
    let applied: Value = serde_json::from_slice(&applied.stdout).expect("JSON applied result");
    assert_eq!(applied["kind"], "answered", "{applied}");
    assert_eq!(
        applied["value"]["done"]["verification"]["kind"], "passed",
        "{applied}"
    );
    applied
}

/// A project of `src/old.ts` and its importer, moved into `src/lib/deep`, which does not exist.
fn moved_into_new_folders() -> (tempfile::TempDir, tempfile::TempDir, String) {
    let root = tempfile::tempdir().expect("workspace");
    let state = tempfile::tempdir().expect("receipt state");
    fs::create_dir(root.path().join("src")).expect("source folder");
    for (file, contents) in [
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"strict":true,"noEmit":true,"module":"NodeNext","moduleResolution":"NodeNext"},"include":["src/**/*.ts"]}"#,
        ),
        ("src/old.ts", "export const n = 1;\n"),
        ("src/use.ts", "export { n } from './old.js';\n"),
    ] {
        fs::write(root.path().join(file), contents).expect("fixture file");
    }
    let args = [
        "change",
        "move",
        "src/old.ts",
        "src/lib/deep/new.ts",
        "--apply",
        "--json",
    ];
    let applied = applied_and_verified(root.path(), state.path(), &args);
    assert_eq!(
        fs::read_to_string(root.path().join("src/use.ts")).expect("importer"),
        "export { n } from './lib/deep/new.js';\n"
    );
    let receipt = applied["value"]["done"]["recovery"]["receipt"]
        .as_str()
        .expect("receipt id")
        .to_owned();
    (root, state, receipt)
}

fn recover(root: &std::path::Path, state: &std::path::Path, receipt: &str) -> (Option<i32>, Value) {
    let recovered = call(
        root,
        state,
        &["change", "recover", receipt, "--json"],
        None,
        &[],
    );
    (
        recovered.status.code(),
        serde_json::from_slice(&recovered.stdout).expect("JSON recovery"),
    )
}

#[test]
fn a_move_into_new_folders_creates_them_and_recovery_removes_them() {
    let (root, state, receipt) = moved_into_new_folders();
    assert!(root.path().join("src/lib/deep/new.ts").is_file());
    let (status, recovered) = recover(root.path(), state.path(), &receipt);
    assert_eq!(status, Some(0), "{recovered}");
    assert_eq!(
        fs::read_to_string(root.path().join("src/old.ts")).expect("restored"),
        "export const n = 1;\n"
    );
    assert!(!root.path().join("src/lib").exists());
    let (again, repeated) = recover(root.path(), state.path(), &receipt);
    assert_eq!(again, Some(0), "{repeated}");
}

#[test]
fn recovery_keeps_a_new_folder_that_received_another_file() {
    let (root, state, receipt) = moved_into_new_folders();
    fs::write(root.path().join("src/lib/notes.txt"), "kept\n").expect("a later save");
    let (status, recovered) = recover(root.path(), state.path(), &receipt);
    assert_eq!(status, Some(2), "{recovered}");
    assert_eq!(
        fs::read_to_string(root.path().join("src/old.ts")).expect("restored"),
        "export const n = 1;\n"
    );
    assert!(!root.path().join("src/lib/deep").exists());
    assert_eq!(
        fs::read_to_string(root.path().join("src/lib/notes.txt")).expect("the save"),
        "kept\n"
    );
    assert!(
        recovered["coverage"]["gaps"]
            .to_string()
            .contains("src/lib"),
        "{recovered}"
    );
}
