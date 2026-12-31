//! The rules of the contract's values, and their form on the wire.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test program states what it expects with a panic; clippy.toml allows that in a test function, and this keeps it for the helpers of the program"
)]
#[path = "values/answer_fixtures.rs"]
mod answer_fixtures;
#[path = "values/answers.rs"]
mod answers;
#[path = "values/evidence.rs"]
mod evidence;
#[path = "values/fixtures.rs"]
mod fixtures;
#[path = "values/origins.rs"]
mod origins;
#[path = "values/paths.rs"]
mod paths;
#[path = "values/refusals.rs"]
mod refusals;
#[path = "values/requests.rs"]
mod requests;
#[path = "values/support.rs"]
mod support;
#[path = "values/text.rs"]
mod text;
