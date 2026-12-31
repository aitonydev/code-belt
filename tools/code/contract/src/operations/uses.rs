//! `uses`: outgoing references inside a symbol's declarations.
use std::num::NonZeroU32;

use crate::operations::chain::CallChain;
use crate::{CodeSymbol, FileAnswer, Gap, Limit, Provider, Reference, Refusal, Selector, ShownDeclaration, Span, Usage};
use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Each identifier inside the selected declarations is resolved, including nested bodies. With
/// `depth` above one, the answer walks the callees of the symbol, outwards, for that many levels;
/// it needs the usage `call`.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Uses {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<crate::ListExpectation>,
    pub target: Selector,
    /// The levels of the call chain, from one at the symbol. Left out, or one: the outgoing
    /// references of the symbol, as the one-level answer gives them.
    #[serde(default)]
    #[specta(type = Option<ait_core::PositiveU32>)]
    pub depth: Option<NonZeroU32>,
    pub usage: Option<Usage>,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UsesAnswer {
    pub symbol: CodeSymbol,
    pub next: crate::Next,
    pub shown: Vec<ShownDeclaration>,
    /// The callees of the symbol, outwards, for a request with a depth above one. Left out for
    /// the one-level answer, so that its wire form does not change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain: Option<CallChain>,
    pub uses: Vec<OutgoingReference>,
    /// Declaration bindings and names defined at their own position are not outgoing references.
    pub not_references: Vec<Span>,
    pub limits: Vec<Limit>,
    pub snapshot: String,
    pub provider: Provider,
}

/// One reference with the targets returned by the compiler. Repeated calls remain distinct.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutgoingReference {
    pub spelling: String,
    pub reference: Reference,
    pub targets: Vec<UsedSymbol>,
}

/// Workspace targets carry their declarations; installed libraries and sources outside admission remain opaque.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum UsedSymbol {
    Workspace {
        symbol: CodeSymbol,
    },
    /// The exact admitted native target, without a fabricated symbol name or declaration.
    WorkspaceTarget {
        range: crate::EditRange,
    },
    External {},
}

/// How one `uses` ends for a symbol target.
pub type UsesSymbolOutcome = Outcome<UsesAnswer, Gap, Refusal>;

/// How one `uses` ends, for a symbol or a file target. It is the outcome the operation answers.
pub type UsesOutcome = Outcome<UsesValue, Gap, Refusal>;

/// The result of a symbol or file target. Symbol answers retain their existing wire shape.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(untagged)]
pub enum UsesValue {
    Symbol(Box<UsesAnswer>),
    File(Box<FileAnswer>),
}

impl Operation for Uses {
    const KEY: &'static str = "uses";
    const COMMAND: &'static str = "code-belt uses";
    const QUESTION: &'static str = "What a symbol calls, reads and imports.";
    const PROPERTIES: Properties = Properties::READ;
    const HOST_OPTIONS: &'static [ait_core::HostOption] = super::session::SESSIONS;
    const ENDINGS: &'static [OutcomeKind] = &OutcomeKind::ALL;
    type Answer = UsesValue;
    type Gap = Gap;
    type Refusal = Refusal;
}

impl std::fmt::Display for UsedSymbol {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::External {} => out.write_str("external source, not inspected"),
            Self::WorkspaceTarget { range } => write!(out, "{range}  native target without a named declaration"),
            Self::Workspace { symbol } => {
                let places = symbol
                    .declarations()
                    .iter()
                    .map(|declaration| declaration.span.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(out, "{}  {places}", symbol.name())
            }
        }
    }
}
