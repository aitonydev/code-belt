//! Implementations are checked by declared identity against the hand-marked construct key.
use crate::asking::{list, place};
use serde_json::Value;

/// The default answer of `refs` for `target` lists exactly the `expected` implementations, in order.
pub(crate) fn assert_implementations(target: &str, outcome: &Value, expected: &[&str]) {
    let actual: Vec<String> = list(&outcome["value"]["implementations"])
        .iter()
        .map(|declaration| place(&declaration["span"]))
        .collect();
    assert_eq!(actual, expected, "{target}");
}
