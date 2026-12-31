//! The admission of programs: an operator executable placed by digest in a private store.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "fixtures and their assertions fail the test directly"
)]

#[path = "program/operator.rs"]
mod operator;
#[path = "program/stage.rs"]
mod stage;
