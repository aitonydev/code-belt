//! `find`: where a name is declared in the workspace, or what the identifier at a place refers to.
//! A name needs no language server: every file that spells the name is read with its syntax tree.
//! A place asks the language provider of its file for the definition, the request that `uses`
//! asks for each outgoing identifier.
use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{Gap, Origin, Position, Refusal, SymbolName, WorkspacePath};
use crate::operations::show::{InlinedMeaning, ShownDeclaration};
use crate::{EditRange, Next};

/// Asks where a name is declared, or what the identifier at a place refers to.
///
/// A request asks one of the two forms and never both: a name, or a place. The form is the `kind`
/// of the request. A name is `Name` or `Holder.Name`; a place is a file and a line and a column,
/// both from 1, with the column counted in characters.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Find {
    /// The population counts examined code and format files, including files with no matching name.
    /// An unreadable file contributes a named gap and does not increase the population.
    Name {
        name: SymbolName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expect: Option<crate::ListExpectation>,
    },
    /// One identifier in a file, such as `src/mail.ts:12:9`. The population is what the provider
    /// says the identifier refers to.
    Place {
        file: WorkspacePath,
        at: Position,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expect: Option<crate::ListExpectation>,
    },
}

impl Operation for Find {
    const KEY: &'static str = "find";
    const COMMAND: &'static str = "code-belt find";
    const QUESTION: &'static str = "Where a name is declared in the workspace, or what the identifier at a place refers to.";
    const PROPERTIES: Properties = Properties::READ;
    const HOST_OPTIONS: &'static [ait_core::HostOption] = super::session::SESSIONS;
    const ENDINGS: &'static [OutcomeKind] = &[
        OutcomeKind::Answered,
        OutcomeKind::Incomplete,
        OutcomeKind::Refused,
        OutcomeKind::Cancelled,
        OutcomeKind::Unavailable,
    ];
    type Answer = FindAnswer;
    type Gap = Gap;
    type Refusal = Refusal;
}

/// One declaration of the name, with the name that selects it in its file: the name inside the
/// declaring file, from the outermost holder inwards. With the file of the span it is the
/// selector of `show` and `refs`: `path#Holder.Name`.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Found {
    pub name: SymbolName,
    pub declaration: ShownDeclaration,
    /// Previously recorded lists for an unambiguous top-level declaration, under the budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meaning: Option<Box<InlinedMeaning>>,
    /// Continue in the file when its full lists did not fit in the search answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Box<Next>>,
}

/// One definition that the language provider gives for a place.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Definition {
    /// A declaration in a file of the workspace, with what the outline of that file says of it.
    Workspace { origin: Origin, found: Found },
    /// The provider's exact workspace target when it has no named declaration projection.
    /// Endpoints count characters from one; an empty target keeps its equal endpoints.
    /// This is a location, not a symbol selector or evidence of an additional declaration.
    WorkspaceTarget { origin: Origin, range: EditRange },
    /// A definition outside the workspace: a package in `node_modules`, or the standard library.
    /// It is named by the path that the provider gives. Code Belt does not read that file.
    Outside { origin: Origin, path: String },
}

/// What `find` answers, in the form that the request asked.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FindAnswer {
    /// Every declaration of the name outside the bodies of functions, in the order of file and
    /// position. A name declared inside the body of a function is local to it, and is not listed.
    Names { found: Vec<Found> },
    /// Each definition of the identifier at the place, workspace declarations first, each group in
    /// the order of file and position. A place with no definition is a gap, never an empty answer.
    Place { definitions: Vec<Definition> },
}

/// How one `find` ends.
pub type FindOutcome = Outcome<FindAnswer, Gap, Refusal>;

#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
