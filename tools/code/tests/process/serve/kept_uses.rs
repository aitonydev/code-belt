//! Incoming and outgoing references through one kept process, including the typed stdin caller.

use std::io::Write;
use std::path::Path;
use std::process::{Output, Stdio};

use serde_json::{Value, json};

use super::keeper::Keeper;
use super::support::{running_below, two_files};
use crate::asking::assert_pinned_tsrs;
use crate::graph::answer;

#[test]
fn outgoing_and_incoming_questions_share_one_kept_provider() {
    assert_pinned_tsrs();
    let root = two_files();
    let keeper = Keeper::new("4");
    let incoming = keeper.ask(root.path());
    let servers = running_below(keeper.pid());
    assert_eq!(servers.len(), 1);

    let target = "src/main.ts#line";
    let expected = answer(root.path(), &["uses", target, "--json"], 0);
    let output = keeper
        .question(root.path(), &["uses", target])
        .output()
        .expect("run kept uses");
    assert_eq!(answered(&output), expected);
    assert_eq!(answered(&request(&keeper, root.path())), expected);
    assert_eq!(keeper.ask(root.path()), incoming);
    assert_eq!(running_below(keeper.pid()), servers);
}

fn request(keeper: &Keeper, root: &Path) -> Output {
    let mut child = keeper
        .question(root, &["uses", "--request", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run the typed kept request");
    let request = json!({"target":{"kind":"symbol","file":"src/main.ts","name":["line"]}});
    writeln!(child.stdin.take().expect("request input"), "{request}").expect("send the request");
    child.wait_with_output().expect("the kept request ends")
}

fn answered(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("the kept answer")
}
