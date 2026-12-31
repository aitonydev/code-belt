//! The text of the files in `generated/`, and the contract that an executable embeds from them.
//!
//! `contract`, `schema` and `operations` are the committed `generated/` files. `builder` makes the
//! same files from the Rust types of this crate (feature `export`); the toolkit decides their
//! form (`ait_core::ContractBuilder`), so the files of every tool are alike.
//!
//! To write the files again after a change of a type: `cargo run --locked -p ait-test`.
use ait_core::ContractBuilder;

ait_core::embed_contract!("../generated");

/// Every operation of the contract, each from its declaration. A new operation is one new line
/// here. `code-belt serve` serves this list. The refinements of this tool's types apply once, here,
/// not in each operation: every declaration would repeat them.
pub fn builder() -> ContractBuilder {
    use crate::operations::ask::Ask;
    use crate::operations::can_delete::CanDeleteMany;
    use crate::operations::change::{
        ChangeAction, ChangeActionList, ChangeApply, ChangeBatch, ChangeDelete, ChangeImports, ChangeMove, ChangeRecover,
        ChangeRename, ChangeReplace, ChangeRewrite, ChangeRewriteFile,
    };
    use crate::operations::find::Find;
    use crate::operations::matching::Match;
    use crate::operations::probe::{Probe, runtime::ProbeRuntime};
    use crate::operations::reach::Reach;
    use crate::operations::refs::Refs;
    use crate::operations::session::{SessionStatus, SessionStop};
    use crate::operations::setup::Setup;
    use crate::operations::show::Show;
    use crate::operations::unused::Unused;
    use crate::operations::uses::Uses;
    crate::model::refine_evidence(crate::model::refine(
        ContractBuilder::new("code-belt", "CodeBelt", env!("CARGO_PKG_NAME"))
            .alias::<ait_core::Effected<crate::ChangePlan, crate::ChangeDone>>("Effected")
            .alias::<ait_core::Effected<crate::ReplacePlan, crate::ReplaceDone>>("EffectedReplace")
            .op::<Refs>()
            .op::<CanDeleteMany>()
            .op::<Find>()
            .op::<Show>()
            .op::<Unused>()
            .op::<ChangeRename>()
            .op::<ChangeMove>()
            .op::<ChangeApply>()
            .op::<ChangeRecover>()
            .op::<ChangeReplace>()
            .op::<ChangeBatch>()
            .op::<ChangeRewrite>()
            .op::<ChangeRewriteFile>()
            .op::<ChangeActionList>()
            .op::<ChangeAction>()
            .op::<ChangeImports>()
            .op::<ChangeDelete>()
            .op::<Uses>()
            .op::<Match>()
            .op::<Probe>()
            .op::<ProbeRuntime>()
            .op::<Reach>()
            .op::<Ask>()
            .op::<SessionStatus>()
            .op::<SessionStop>()
            .op::<Setup>()
            .value::<crate::ChangeSet>("changeSet")
            .value::<Reach>("reachRequest")
            .value::<crate::ReachAnswer>("reachAnswer")
            .value::<crate::Freshness>("freshness")
            .describes::<crate::DescribeAnswer>("evidence")
            .python(
                "code_belt.py",
                &["refs", "unused", "change-rename", "change-delete", "uses"],
            ),
    ))
}
