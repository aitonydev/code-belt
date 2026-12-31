use super::basis::NonEmptyEvidenceText;
use super::declaration::CodeSymbol;
use super::evidence::Freshness;
use super::git::GitRevision;
use super::line_text::LineText;
use super::symbol::{Selector, SymbolName};
use super::workspace::{Span, WorkspacePath};

/// Portable rules stay beside the values; the native constructors still check relationships.
pub(crate) fn refine(contract: ait_core::ContractBuilder) -> ait_core::ContractBuilder {
    use ait_core::{Refinement, Rule};
    contract
        .refine::<WorkspacePath>(&[Refinement { path: &[], rules: &[Rule::MinLength(1)] }])
        .refine::<LineText>(&[Refinement { path: &[], rules: &[Rule::MaxLength(LineText::MAX)] }])
        .refine::<GitRevision>(&[Refinement {
            path: &[],
            rules: &[Rule::Pattern(
                r"^[^-\u0000-\u001f\u007f-\u009f][^\u0000-\u001f\u007f-\u009f]*(?![\s\S])",
            )],
        }])
        .refine::<SymbolName>(&[Refinement { path: &[], rules: &[Rule::MinItems(1)] }])
        .refine::<CodeSymbol>(&[Refinement { path: &["declarations"], rules: &[Rule::MinItems(1)] }])
        .refine::<crate::FileMode>(&[Refinement {
            path: &[],
            rules: &[Rule::Number { minimum: 0, maximum: 0o7777, integer: true }],
        }])
}

/// Evidence values include standalone projections as well as operation inputs and outputs.
pub(crate) fn refine_evidence(contract: ait_core::ContractBuilder) -> ait_core::ContractBuilder {
    use ait_core::{Refinement, Rule};
    contract
        .refine::<NonEmptyEvidenceText>(&[Refinement { path: &[], rules: &[Rule::MinLength(1)] }])
        .refine::<Freshness>(&[Refinement { path: &["changed"], rules: &[Rule::MinItems(1)] }])
        .refine::<Selector>(&[Refinement { path: &[], rules: &[Rule::OrderedFields { first: "first", last: "last" }] }])
        .refine::<Span>(&[Refinement { path: &[], rules: &[Rule::OrderedPositions { first: "start", last: "end" }] }])
}
