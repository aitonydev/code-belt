//! The depth-two chain out of a function that has two sibling initializers. Its rows are its callees
//! and their callees, and no row is a call of the constant or the static beside it.

use serde_json::{Value, json};

use super::chain_drawn::{drawn, drawn_rows};
use super::*;

#[test]
fn a_depth_two_chain_out_of_run_excludes_the_calls_of_its_sibling_initializers() {
    let root = make_fixture("rust-sibling-initializer");
    let answer: Value = outcome(
        root.path(),
        "uses",
        "src/lib.rs#run",
        &["--usage", "call", "--depth", "2"],
        0,
    );
    assert_eq!(answer["kind"], "answered", "{answer}");
    let chain = &answer["value"]["chain"];
    assert_eq!(
        chain["end"],
        json!({"kind": "at_depth", "depth": 2}),
        "{chain}"
    );
    assert_eq!(
        drawn_rows(chain),
        vec![
            drawn(0, "run (src/lib.rs:23)", "", None),
            drawn(
                1,
                "step_one (src/lib.rs:11)",
                "1 call: src/lib.rs:24:14",
                None
            ),
            drawn(
                1,
                "step_two (src/lib.rs:19)",
                "1 call: src/lib.rs:24:5",
                None
            ),
            drawn(
                2,
                "leaf (src/lib.rs:15)",
                "1 call: src/lib.rs:20:5",
                Some("not walked: the chain stops at depth 2"),
            ),
        ],
        "the chain of run holds its two callees and the callee of step_two, and nothing of LIMIT or SEED"
    );
}
