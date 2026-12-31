//! The reading of a reach answer: the file of each reached entry, with its depth. A reached entry
//! holds either its module edge or its place of reference to a changed symbol.

use serde_json::Value;

use crate::asking::{list, text};

/// The file of a reached entry: the file of its place of reference, or of its module edge.
fn reached_file(entry: &Value) -> &str {
    let via = &entry["via"];
    let place = if via.get("at").is_some() {
        &via["at"]
    } else {
        &via["from"]
    };
    text(&place["file"])
}

/// The reached files of an answer, each with its depth, in the order of the answer.
pub(crate) fn reached_at_depth(found: &Value) -> Vec<(&str, u64)> {
    list(&found["value"]["reached"])
        .iter()
        .map(|entry| {
            (
                reached_file(entry),
                entry["depth"].as_u64().expect("a depth"),
            )
        })
        .collect()
}
