//! `unused` asked with the lifetime `kept` is answered by the keeper's own language server.

use serde_json::Value;

use super::keeper::Keeper;
use super::support::{running_below, two_files};
use crate::graph::answer;

#[test]
fn unused_is_answered_by_the_keeper_and_shares_its_server_with_refs() {
    let root = two_files();
    let expected = answer(root.path(), &["unused", "--sessions", "call", "--json"], 0);
    let keeper = Keeper::new("1");
    let output = keeper
        .question(root.path(), &["unused"])
        .output()
        .expect("kept unused");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).expect("outcome"),
        expected
    );
    let servers = running_below(keeper.pid());
    assert_eq!(servers.len(), 1, "the keeper holds one server: {servers:?}");
    assert_eq!(keeper.ask(root.path())["kind"], "answered");
    assert_eq!(
        running_below(keeper.pid()),
        servers,
        "refs after unused must use the server that unused left"
    );
}
