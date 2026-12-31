//! The probes and their stable command-line and wire names.

use std::str::FromStr;

use serde::{Deserialize, Serialize};
use specta::Type;

/// The probes that `code-belt` runs. The wire name is the one the command line takes.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProbeName {
    /// Which values from outside the program reach a typed use with a validator, a cast, or nothing.
    TypeSafety,
    /// Which names each module exports, so that its public surface can be set against its code.
    Encapsulation,
    /// Which distinct modules depend on each other and which participate in cycles.
    Coupling,
    /// Which declarations have complete evidence that nothing uses them.
    DeadCode,
    /// Which declarations have no statically observed path from a workspace test.
    TestReach,
    /// Which recognized dependency decorators use a string token.
    Injection,
    /// Whether an admitted Convex API module-map projection matches its sources.
    GeneratedFresh,
}

impl ProbeName {
    /// Every probe, in the order of the contract.
    const ALL: [Self; 7] = [
        Self::TypeSafety,
        Self::Encapsulation,
        Self::Coupling,
        Self::DeadCode,
        Self::TestReach,
        Self::Injection,
        Self::GeneratedFresh,
    ];

    /// The name of the probe on the wire and the command line.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TypeSafety => "type-safety",
            Self::Encapsulation => "encapsulation",
            Self::Coupling => "coupling",
            Self::DeadCode => "dead-code",
            Self::TestReach => "test-reach",
            Self::Injection => "injection",
            Self::GeneratedFresh => "generated-fresh",
        }
    }
}

impl FromStr for ProbeName {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|name| name.as_str() == text)
            .ok_or_else(|| {
                let known: Vec<&str> = Self::ALL.iter().map(|name| name.as_str()).collect();
                format!("{text} is not a probe; the probes are {}", known.join(", "))
            })
    }
}
