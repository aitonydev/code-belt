//! Reach over a full path: a call that names its item from the crate root, with no `use`, is a
//! reference of the module that declares the item, so its caller is reached.

use crate::asking::{list, text};
use crate::graph::answer;
use crate::keys::make_fixture;

#[test]
fn a_call_by_full_path_reaches_its_caller_with_no_use() {
    let root = make_fixture("rust-full-path");
    let found = answer(
        root.path(),
        &["reach", "--file", "src/grounding/code.rs", "--json"],
        0,
    );
    assert_eq!(found["kind"], "answered");
    let reached = list(&found["value"]["reached"])
        .iter()
        .any(|item| text(&item["via"]["from"]["file"]) == "src/caller.rs");
    assert!(reached, "{found}");
}
