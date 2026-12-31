//! The pinned programs that the process tier names in its answers. The expected name comes from
//! the program catalogue that Code Belt embeds, read as that same file, so that a pin bump needs no
//! edit to the tests. The test program may not depend on the crate that owns the catalogue.

use serde_json::Value;

const CATALOGUE: &str = include_str!("../../../../crates/core/src/program/tool-list.json");

/// The version of the Fallow that the catalogue pins: the first listed Fallow, which is the pin
/// that Code Belt resolves.
pub(crate) fn pinned_fallow_version() -> String {
    let catalogue: Value = serde_json::from_str(CATALOGUE).expect("the catalogue is JSON");
    catalogue["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|tool| tool["name"] == "fallow")
        .and_then(|tool| tool["version"].as_str())
        .expect("the catalogue pins Fallow")
        .to_owned()
}

/// The program that Code Belt names for the pinned Fallow in an answer: `fallow` and its pinned version.
pub(crate) fn pinned_fallow() -> String {
    format!("fallow {}", pinned_fallow_version())
}
