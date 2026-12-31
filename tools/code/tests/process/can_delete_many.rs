//! `can-delete-many` through the built executable: one answer for several targets, in request
//! order, with each target's own verdict. A target that names no symbol is refused in its own
//! entry, and the request then ends incomplete. A request that cannot run is refused whole.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

use crate::keys::workspace;

const STORE: &str = "export function used(): number {\n  return 1;\n}\n\nexport function unusedThing(): void {}\n";
const MAIN: &str = "import { used } from './store';\nconsole.log(used());\n";

const DECORATED: &str = "\
declare function decorate(...args: any[]): any;
@decorate
export class Registered { callback() {} }
export class Partial {
  @decorate
  callback() {}
  @decorate
  field = 1;
  parameter(@decorate value: string) { return value; }
  plain() {}
}
// @decorate
export function plain() { return '@decorate'; }
export class Constructed {
  constructor(@decorate public token: string) {}
}
export class Computed { @decorate ['x' + 'y']() {} }
export class Accessed { @decorate accessor value = 1; }
";

const DECORATED_NAMES: &[&str] = &[
    "Registered",
    "Registered.callback",
    "Partial",
    "Partial.callback",
    "Partial.field",
    "Partial.parameter",
    "Constructed",
    "Constructed.token",
    "Computed",
    "Accessed.value",
];

#[test]
fn decorators_keep_implicit_callback_uses_undecided_without_polluting_plain_siblings() {
    let root = workspace(&[("src/callback.ts", DECORATED)], false);
    for name in DECORATED_NAMES {
        let target = format!("src/callback.ts#{name}");
        let output = crate::asking::code(root.path(), &["can-delete", &target, "--json"]);
        let value = reply(&output);
        assert_eq!(output.status.code(), Some(2), "{target}: {value}");
        assert_eq!(value["kind"], "incomplete", "{target}: {value}");
        let gaps = crate::asking::list(&value["coverage"]["gaps"]);
        assert_eq!(gaps.len(), 1, "{target}: {value}");
        assert_eq!(gaps[0]["kind"], "no_verdict");
        assert_eq!(gaps[0]["file"], "src/callback.ts");
        assert_ne!(crate::asking::list(&gaps[0]["at"]).len(), 0);
        assert!(crate::asking::text(&gaps[0]["reason"]).contains("decorator"));
        assert_eq!(value["value"]["references"], json!([]));
    }
    for (name, line) in [("Partial.plain", "10"), ("plain", "13")] {
        let target = format!("src/callback.ts#{name}");
        let output = crate::asking::code(
            root.path(),
            &["can-delete", &target, "--line", line, "--json"],
        );
        let value = reply(&output);
        assert_eq!(output.status.code(), Some(0), "{target}: {value}");
        assert_eq!(value["kind"], "answered", "{target}: {value}");
    }
    let output = crate::asking::code(
        root.path(),
        &[
            "can-delete-many",
            "src/callback.ts#Partial.callback",
            "src/callback.ts#Partial.plain",
            "--json",
        ],
    );
    let value = reply(&output);
    assert_eq!(output.status.code(), Some(2), "{value}");
    let entries = crate::asking::list(&value["value"]["entries"]);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["outcome"]["kind"], "incomplete", "{value}");
    assert_eq!(entries[1]["outcome"]["kind"], "answered", "{value}");
}

#[test]
fn decorated_callbacks_are_not_listed_unused_or_deleted_without_implicit_use_evidence() {
    let root = workspace(&[("src/callback.ts", DECORATED)], false);
    let output = crate::asking::code(root.path(), &["unused", "src", "--json"]);
    let value = reply(&output);
    assert_eq!(output.status.code(), Some(2), "{value}");
    let unused = crate::unused::listed_unused(&value);
    assert!(unused.contains("src/callback.ts#plain"), "{value}");
    for name in DECORATED_NAMES {
        assert!(
            !unused.contains(&format!("src/callback.ts#{name}")),
            "{name}: {value}"
        );
    }
    let output = crate::asking::code(
        root.path(),
        &[
            "change",
            "delete",
            "src/callback.ts#Partial.callback",
            "--apply",
            "--json",
        ],
    );
    let value = reply(&output);
    assert_eq!(output.status.code(), Some(3), "{value}");
    assert_eq!(
        value["refusal"]["why"]["kind"], "delete_not_allowed",
        "{value}"
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join("src/callback.ts")).expect("source"),
        DECORATED
    );
}

fn files() -> Vec<(&'static str, &'static str)> {
    vec![("src/store.ts", STORE), ("src/main.ts", MAIN)]
}

fn path(root: &Path) -> &str {
    root.to_str().expect("workspace path is UTF-8")
}

/// Runs `can-delete-many` with the targets on the command line and `--json`.
fn by_arguments(root: &Path, targets: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_code-belt"))
        .env("CODE_BELT_SESSIONS", "call")
        .args(["can-delete-many", "--workspace", path(root), "--json"])
        .args(targets)
        .output()
        .expect("Code Belt starts")
}

/// Runs `can-delete-many` with a request on standard input, as a host sends it.
fn by_request(root: &Path, request: &Value) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_code-belt"))
        .env("CODE_BELT_SESSIONS", "call")
        .args([
            "can-delete-many",
            "--request",
            "-",
            "--workspace",
            path(root),
            "--json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Code Belt starts");
    child
        .stdin
        .take()
        .expect("standard input is piped")
        .write_all(request.to_string().as_bytes())
        .expect("the request is written");
    child.wait_with_output().expect("Code Belt ends")
}

fn reply(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("the reply is JSON")
}

#[test]
fn targets_are_answered_in_request_order_with_their_own_verdicts() {
    let root = workspace(&files(), true);
    let output = by_arguments(
        root.path(),
        &["src/store.ts#unusedThing", "src/store.ts#used"],
    );
    let answer = reply(&output);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(answer["kind"], "answered");
    let entries = answer["value"]["entries"].as_array().expect("the entries");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["target"]["name"], json!(["unusedThing"]));
    assert_eq!(entries[1]["target"]["name"], json!(["used"]));
    assert_eq!(entries[0]["outcome"]["kind"], "answered");
    assert_eq!(entries[1]["outcome"]["kind"], "answered");
    assert_eq!(entries[0]["outcome"]["value"]["references"], json!([]));
    assert_eq!(
        entries[1]["outcome"]["value"]["references"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
}

#[test]
fn a_target_that_names_no_symbol_is_refused_in_its_own_entry_and_the_request_is_incomplete() {
    let root = workspace(&files(), true);
    let output = by_arguments(
        root.path(),
        &["src/store.ts#unusedThing", "src/store.ts#nope"],
    );
    let answer = reply(&output);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(answer["kind"], "incomplete");
    let entries = answer["value"]["entries"].as_array().expect("the entries");
    assert_eq!(entries[0]["outcome"]["kind"], "answered");
    assert_eq!(entries[1]["outcome"]["kind"], "refused");
    assert_eq!(entries[1]["outcome"]["refusal"]["kind"], "symbol_not_found");
    let gaps = answer["coverage"]["gaps"].as_array().expect("the gaps");
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0]["kind"], "no_verdict");
    assert_eq!(gaps[0]["file"], "src/store.ts");
}

/// Asserts that the whole request was refused for `refusal`, with the exit code of a refusal.
fn assert_refused_whole(output: &Output, refusal: &str) {
    let answer = reply(output);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(answer["kind"], "refused");
    assert_eq!(answer["refusal"]["kind"], refusal);
}

#[test]
fn a_position_refuses_the_whole_request_before_any_target_is_asked() {
    let root = workspace(&files(), true);
    let request = json!({"targets":[
        {"kind":"symbol","file":"src/store.ts","name":["unusedThing"]},
        {"kind":"place","file":"src/store.ts","at":{"line":1,"column":1}}
    ]});
    let output = by_request(root.path(), &request);
    assert_refused_whole(&output, "symbol_target_required");
}

#[test]
fn symbol_file_and_anchor_verdicts_share_one_request_in_order() {
    let mut contents = files();
    contents.extend([
        ("guide.md", "# Keep\n"),
        ("readme.md", "[keep](guide.md#keep)\n"),
    ]);
    let root = workspace(&contents, true);
    let targets = ["guide.md#keep", "src/store.ts#used", "src/store.ts"];
    let output = by_arguments(root.path(), &targets);
    let found = reply(&output);
    assert_eq!(output.status.code(), Some(0), "{found}");
    let entries = crate::asking::list(&found["value"]["entries"]);
    assert_eq!(entries.len(), 3, "{found}");
    assert_eq!(entries[0]["target"]["kind"], "anchor");
    assert_eq!(
        entries[0]["outcome"]["value"]["formatReferences"][0]["from"]["file"],
        "readme.md"
    );
    assert_eq!(entries[1]["target"]["kind"], "symbol");
    assert_eq!(
        entries[1]["outcome"]["value"]["references"][0]["span"]["file"],
        "src/main.ts"
    );
    assert_eq!(entries[2]["target"]["kind"], "file");
    assert_eq!(
        entries[2]["outcome"]["value"]["moduleEdges"][0]["from"]["file"],
        "src/main.ts"
    );
    let request = json!({"targets":[
        {"kind":"anchor","file":"guide.md","anchor":"keep"},
        {"kind":"symbol","file":"src/store.ts","name":["used"]},
        {"kind":"file","file":"src/store.ts"}
    ]});
    let wire = by_request(root.path(), &request);
    assert_eq!(wire.status.code(), Some(0));
    assert_eq!(reply(&wire), found);
}

#[test]
fn more_targets_than_the_limit_refuse_the_whole_request() {
    let root = workspace(&files(), true);
    let many: Vec<&str> = std::iter::repeat_n("src/store.ts#used", 33).collect();
    let output = by_arguments(root.path(), &many);
    assert_refused_whole(&output, "too_many_targets");
    let target = json!({"kind": "symbol", "file": "src/store.ts", "name": ["used"]});
    let request = json!({"targets": vec![target; 33]});
    let typed = by_request(root.path(), &request);
    assert_refused_whole(&typed, "too_many_targets");
    let mut served = crate::serve::support::Server::start(root.path(), &[]);
    assert_eq!(
        served.ask("can-delete-many", &request)["result"],
        reply(&typed)
    );
}

#[test]
fn one_positional_target_has_the_same_batch_answer_as_standard_input() {
    let root = workspace(
        &[
            ("guide.md", "# Keep\n"),
            ("readme.md", "[keep](guide.md#keep)\n"),
        ],
        true,
    );
    let positional = by_arguments(root.path(), &["guide.md#keep"]);
    let request = json!({"targets": [{"kind": "anchor", "file": "guide.md", "anchor": "keep"}]});
    let typed = by_request(root.path(), &request);
    let expected = reply(&typed);
    assert_eq!(typed.status.code(), Some(0), "{expected}");
    let entries = crate::asking::list(&expected["value"]["entries"]);
    assert_eq!(entries.len(), 1, "{expected}");
    assert_eq!(
        entries[0]["outcome"]["value"]["formatReferences"][0]["from"]["file"],
        "readme.md"
    );
    let mut served = crate::serve::support::Server::start(root.path(), &[]);
    assert_eq!(served.ask("can-delete-many", &request)["result"], expected);
    assert_eq!(positional.status.code(), Some(0), "{positional:?}");
    assert_eq!(reply(&positional), expected);
    let single = crate::asking::code(root.path(), &["can-delete", "guide.md#keep", "--json"]);
    assert_eq!(single.status.code(), Some(1), "{single:?}");
    assert_eq!(reply(&single), entries[0]["outcome"]);
}

#[test]
fn standard_input_answers_the_same_as_the_command_line_and_refuses_an_empty_request() {
    let root = workspace(&files(), true);
    let targets = ["src/store.ts#unusedThing", "src/store.ts#used"];
    let by_line = reply(&by_arguments(root.path(), &targets));
    let request: Value = serde_json::from_str(include_str!("../fixtures/can-delete-many/request.json"))
        .expect("the wire request fixture is JSON");
    let by_stdin = by_request(root.path(), &request);
    assert_eq!(by_stdin.status.code(), Some(0));
    assert_eq!(reply(&by_stdin)["value"], by_line["value"]);

    let empty = by_request(root.path(), &json!({"targets": []}));
    assert_eq!(empty.status.code(), Some(3));
    assert_eq!(reply(&empty)["refusal"]["kind"], "no_targets");
}

/// One answer weighs a list: a verdict and the first reference of each name, never a whole `refs`.
#[test]
fn can_delete_of_several_names_gives_one_verdict_for_each() {
    let root = workspace(&files(), false);
    let output = Command::new(env!("CARGO_BIN_EXE_code-belt"))
        .env("CODE_BELT_SESSIONS", "call")
        .args([
            "can-delete",
            "src/store.ts#used",
            "src/store.ts#unusedThing",
            "--workspace",
            path(root.path()),
        ])
        .output()
        .expect("Code Belt starts");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "src/store.ts#used\n  no: 2 references to used\n    src/main.ts:1:10  import { used } from './store';\n\
         src/store.ts#unusedThing\n  yes: no reference to unusedThing in this workspace\n\
         all references of one: code-belt refs PATH#NAME\n"
    );
}

/// Python resolves an import to the stub beside a module, and the callers of the source go through it.
#[test]
#[ignore = "requires the private pinned basedpyright 1.40.3 program"]
fn the_callers_of_a_python_function_are_found_through_the_stub_of_its_package() {
    let root = workspace(
        &[
            ("shop/__init__.py", "from ._price import total\n"),
            (
                "shop/__init__.pyi",
                "def total(items: list[int]) -> int: ...\n",
            ),
            (
                "shop/_price.py",
                "def total(items):\n    return sum(items)\n",
            ),
            (
                "till.py",
                "from shop import total\n\nprint(total([1, 2]))\n",
            ),
        ],
        false,
    );
    let output = crate::asking::code(root.path(), &["refs", "shop/_price.py#total", "--json"]);
    let value = reply(&output);
    assert_eq!(value["kind"], "answered", "{value}");
    let files: Vec<_> = crate::asking::list(&value["value"]["references"])
        .iter()
        .map(|reference| crate::asking::text(&reference["span"]["file"]))
        .collect();
    assert_eq!(files, ["shop/__init__.py", "till.py", "till.py"], "{value}");
}
