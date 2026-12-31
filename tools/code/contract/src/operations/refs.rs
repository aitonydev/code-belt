//! `refs`: what refers to a symbol.
//!
//! `code-belt can-delete` is this operation, read as yes or no: yes when the answer is complete and
//! nothing depends on the symbol. It has no request and no answer of its own.
use std::num::NonZeroU32;

use ait_core::{Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::FileAnswer;
use crate::model::{
    CodeSymbol, CompilerRegistration, Declaration, FrameworkUse, Gap, Limit, OtherOccurrence, Provider, Reference, Refusal,
    Runnable, Selector, Span, Usage, Verdict, WorkspacePath,
};
use crate::operations::chain::CallChain;
use crate::operations::show::ShownDeclaration;

/// Asks what refers to a symbol.
///
/// One member of the population is one occurrence of the symbol's name, or of a local alias of
/// it, in a source file of the workspace. With `usage`, only the occurrences of that usage are
/// members. With `depth` above one, the answer walks the callers of the symbol, outwards, for that
/// many levels; it needs the usage `call`.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Refs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<crate::ListExpectation>,
    pub target: Selector,
    /// Restricts the listed occurrences to one usage. A deletion expectation considers every usage.
    #[serde(default)]
    pub usage: Option<Usage>,
    /// The levels of the call chain, from one at the symbol. Left out, or one: the references
    /// of the symbol, as the one-level answer gives them.
    #[serde(default)]
    #[specta(type = Option<ait_core::PositiveU32>)]
    pub depth: Option<NonZeroU32>,
}

/// What refers to the symbol, and every other occurrence of its name with the reason why it is
/// not a reference.
///
/// Each member of the population that has a verdict is in exactly one of two lists: `references`
/// or `others`. A member without a verdict is named by an evidence gap of the outcome. Every
/// list is in the order of file and position.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RefsAnswer {
    pub symbol: CodeSymbol,
    pub next: crate::Next,
    /// Each declaration of the symbol as `show` gives it: its kind, whether it is exported, its
    /// head and its lines. In the order of `symbol.declarations`.
    pub shown: Vec<ShownDeclaration>,
    /// The callers of the symbol, outwards, for a request with a depth above one. Left out for
    /// the one-level answer, so that its wire form does not change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain: Option<CallChain>,
    /// Every place that the compiler resolves to the symbol. The names in import statements and
    /// in re-exports are references. A declaration of the symbol is not.
    pub references: Vec<Reference>,
    /// A dependency outside the requested usage. Present when it is needed to decide a deletion
    /// expectation. The reference list still contains only the requested usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfiltered_dependency: Option<Span>,
    /// Declarations that implement or override this symbol, excluding its own declarations.
    pub implementations: Vec<Declaration>,
    /// The files of the declarations that a framework uses by its conventions, with no
    /// reference in the code. A framework use is a dependency: nothing is deleted while one stands.
    pub framework_uses: Vec<FrameworkUse>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compiler_registrations: Vec<CompilerRegistration>,
    /// Native provider runnables associated with the selected declarations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runnables: Vec<Runnable>,
    /// Every occurrence of the name, or of a local alias, that is not a reference.
    pub others: Vec<OtherOccurrence>,
    /// What a change of the symbol must take care of, read from the lists of this answer: each
    /// re-export, each local alias, each generated file that refers to it, in the order of file
    /// and position; then, from `can-delete`, the statement that the symbol shares.
    pub take_care: Vec<Consideration>,
    /// The kinds of use that this answer does not claim to cover.
    pub limits: Vec<Limit>,
    /// Names the state of the files that this answer rests on. Two answers with one snapshot
    /// rest on the same bytes.
    pub snapshot: String,
    pub provider: Provider,
}

/// One thing that a change of the symbol must take care of (rule R13 of the approved answer).
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Consideration {
    /// A file exports the symbol again: a rename must change the re-export, and its callers
    /// may reach the symbol through it.
    ReExport { at: Span },
    /// A file binds the symbol to a local name: a rename leaves that name as it is.
    Alias { name: String, at: Span },
    /// A generated file refers to the symbol: an edit there is lost when it is made again, so
    /// its generator must change.
    GeneratedFile { file: WorkspacePath },
    /// The statement at `at` declares `names` together with the symbol, so a deletion of the whole
    /// statement takes them too: `can-delete` does not say yes, and `change delete` refuses.
    SharedDeclaration { names: Vec<String>, at: Span },
}

impl RefsAnswer {
    /// The declarations of other symbols that the compiler ties to the symbol.
    pub fn related_declarations(&self) -> impl Iterator<Item = &OtherOccurrence> {
        self.others
            .iter()
            .filter(|other| matches!(other.verdict, Verdict::RelatedDeclaration {}))
    }

    /// The other names of the statement that declares the symbol, when it declares several.
    pub fn shared_with(&self) -> Option<&[String]> {
        self.take_care
            .iter()
            .find_map(|consideration| match consideration {
                Consideration::SharedDeclaration { names, .. } => Some(names.as_slice()),
                Consideration::ReExport { .. } | Consideration::Alias { .. } | Consideration::GeneratedFile { .. } => None,
            })
    }

    /// Whether the symbol's own declaration holds the reference.
    fn is_inside_the_symbol(&self, reference: &Reference) -> bool {
        let Some(holder) = &reference.holder else {
            return false;
        };
        let named = holder.name.parts().starts_with(self.symbol.name().parts());
        named
            && self.shown.iter().any(|shown| {
                shown.span.file() == reference.span.file()
                    && shown.lines.first <= holder.lines.first
                    && holder.lines.last <= shown.lines.last
            })
    }

    /// Whether nothing in the workspace depends on the symbol: no place refers to it, and no
    /// declaration of another symbol is tied to it. With a complete outcome this is the yes of
    /// `code-belt can-delete`.
    ///
    /// A tie counts because a deletion can break it: a class method that nothing calls is still
    /// what its interface requires, and a base method that nothing calls still carries the
    /// methods that say `override`.
    ///
    /// A reference inside the symbol itself is none: a function that only calls itself goes with
    /// its own body.
    pub fn nothing_depends_on_the_symbol(&self) -> bool {
        self.unfiltered_dependency.is_none()
            && self.dependency_span().is_none()
            && self.implementations.is_empty()
            && self.framework_uses.is_empty()
            && self.compiler_registrations.is_empty()
            && self.runnables.is_empty()
    }

    /// A reference from outside the symbol, or a related declaration.
    pub fn dependency_span(&self) -> Option<&Span> {
        self.references
            .iter()
            .find(|reference| !self.is_inside_the_symbol(reference))
            .map(|reference| &reference.span)
            .or_else(|| self.related_declarations().next().map(|other| &other.span))
    }
}

/// How one `refs` ends for a symbol target.
pub type RefsSymbolOutcome = Outcome<RefsAnswer, Gap, Refusal>;

/// How one `refs` ends, for a symbol or a file target. It is the outcome the operation answers.
pub type RefsOutcome = Outcome<RefsValue, Gap, Refusal>;

/// The result of a symbol or file target. Symbol answers retain their existing wire shape.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(untagged)]
pub enum RefsValue {
    Symbol(Box<RefsAnswer>),
    File(Box<FileAnswer>),
}

impl Operation for Refs {
    const KEY: &'static str = "refs";
    const COMMAND: &'static str = "code-belt refs";
    const QUESTION: &'static str = "What refers to a symbol.";
    const PROPERTIES: Properties = Properties::READ;
    const HOST_OPTIONS: &'static [ait_core::HostOption] = super::session::SESSIONS;
    const ENDINGS: &'static [OutcomeKind] = &OutcomeKind::ALL;
    type Answer = RefsValue;
    type Gap = Gap;
    type Refusal = Refusal;
}
