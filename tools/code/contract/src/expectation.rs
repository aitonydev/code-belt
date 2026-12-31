//! The expectation vocabulary shared by list requests and the command line.

use serde::{Deserialize, Serialize};
use specta::Type;

/// A condition on the complete, live result of a list question.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListExpectation {
    /// No member, after at least one input was examined. Gaps never meet this condition.
    None,
}

impl std::str::FromStr for ListExpectation {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "none" => Ok(Self::None),
            _ => Err("the supported list expectation is none"),
        }
    }
}
