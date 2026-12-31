use serde::{Deserialize, Serialize};
use specta::Type;

/// How one operation call ended.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum OutcomeKind {
    /// The operation examined what it was asked to and gives its answer.
    Answered,
    /// The operation answered, and part of what it was asked to examine is missing.
    Incomplete,
    /// The operation will not do what was asked, and says why.
    Refused,
    /// The caller stopped the operation before it ended.
    Cancelled,
    /// The operation could not run, because something it needs is not there.
    Unavailable,
}

impl OutcomeKind {
    /// Every kind, in the order of the contract.
    pub const ALL: [Self; 5] = [
        Self::Answered,
        Self::Incomplete,
        Self::Refused,
        Self::Cancelled,
        Self::Unavailable,
    ];

    /// The name of the kind on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Answered => "answered",
            Self::Incomplete => "incomplete",
            Self::Refused => "refused",
            Self::Cancelled => "cancelled",
            Self::Unavailable => "unavailable",
        }
    }
}

/// The typed result of one operation call.
///
/// `T` is the answer of the operation, `G` is one evidence gap of the tool, and `R` is its refusal.
///
/// A tool never chooses between `Answered` and `Incomplete`. [`Outcome::settle`] chooses, from the
/// evidence gaps. So an answer that holds a gap cannot be given as a complete answer, and the wire
/// form of a complete answer has no place for a gap.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[specta(inline)]
pub enum Outcome<T, G, R> {
    /// The operation examined every member of its population and gives its answer.
    Answered { value: T, coverage: Whole },
    /// The operation answered, and part of its population could not be examined.
    Incomplete { value: T, coverage: Partial<G> },
    /// The operation will not do what was asked, and says why.
    Refused { refusal: R },
    /// The operation could not run, because something it needs is not there.
    Unavailable { missing: Missing },
    /// The caller stopped the operation before it ended.
    ///
    /// It is written with braces so that the wire form refuses an unknown field beside the kind:
    /// serde does not check the fields of a variant that has none.
    Cancelled {},
}

impl<T, G, R> Outcome<T, G, R> {
    /// Ends an operation that has an answer.
    ///
    /// `population` is the number of members that the operation had to examine. Each tool says
    /// what a member is. With no gap the outcome is `Answered`; with any gap it is `Incomplete`.
    pub fn settle(value: T, population: u32, gaps: Vec<G>) -> Self {
        if gaps.is_empty() {
            Self::Answered { value, coverage: Whole { population } }
        } else {
            Self::Incomplete { value, coverage: Partial { population, gaps } }
        }
    }

    /// How this call ended.
    pub const fn kind(&self) -> OutcomeKind {
        match self {
            Self::Answered { .. } => OutcomeKind::Answered,
            Self::Incomplete { .. } => OutcomeKind::Incomplete,
            Self::Refused { .. } => OutcomeKind::Refused,
            Self::Unavailable { .. } => OutcomeKind::Unavailable,
            Self::Cancelled {} => OutcomeKind::Cancelled,
        }
    }
}

/// The coverage of a complete answer: every member of the population was examined.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Whole {
    /// The number of members that the operation examined.
    pub population: u32,
}

/// The coverage of an incomplete answer: the population, and the evidence gaps. It always holds
/// at least one gap.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    try_from = "PartialOnTheWire<G>",
    bound(deserialize = "G: Deserialize<'de>")
)]
#[specta(inline, type = PartialOnTheWire<G>)]
pub struct Partial<G> {
    population: u32,
    gaps: Vec<G>,
}

impl<G> Partial<G> {
    /// An incomplete answer names at least this many evidence gaps, in every projection.
    pub(crate) const MIN_GAPS: usize = 1;
    /// The number of members that the operation had to examine.
    pub const fn population(&self) -> u32 {
        self.population
    }

    /// What could not be examined. Never empty.
    pub fn gaps(&self) -> &[G] {
        &self.gaps
    }
}

/// The wire form of [`Partial`], before the rule of at least one gap is checked.
#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[specta(inline)]
struct PartialOnTheWire<G> {
    /// The number of members that the operation had to examine.
    population: u32,
    /// What could not be examined. Never empty.
    gaps: Vec<G>,
}

impl<G> TryFrom<PartialOnTheWire<G>> for Partial<G> {
    type Error = &'static str;

    fn try_from(wire: PartialOnTheWire<G>) -> Result<Self, Self::Error> {
        if wire.gaps.len() < Self::MIN_GAPS {
            return Err("an incomplete outcome names at least one evidence gap");
        }
        Ok(Self { population: wire.population, gaps: wire.gaps })
    }
}

/// Something that an operation needs and that is not on this machine.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Missing {
    /// What is missing, in words a person can act on.
    pub what: String,
    /// The command that puts it there.
    pub get_it_with: String,
}

impl std::fmt::Display for Missing {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "unavailable: {}\nget it with: {}",
            self.what, self.get_it_with
        )
    }
}
