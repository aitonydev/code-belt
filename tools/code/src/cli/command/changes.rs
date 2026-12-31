//! Construct change requests from positional arguments and standard input.

use super::grammar::{Batch, Delete, FromInput, Replace, Rewriting};
use super::{Change, batch_form, serving, stdin_text};
use crate::cli::text;
use ait_cli::{Call, Settled};
use ait_core::Outcome;
use code_contract::{
    BATCH_MAX_BYTES, ChangeAction, ChangeActionList, ChangeApplyOutcome, ChangeBatch, ChangeBatchOutcome, ChangeDelete,
    ChangeDeleteOutcome, ChangeImports, ChangeMove, ChangeRecover, ChangeRefusal, ChangeRename, ChangeReplace,
    ChangeReplaceOutcome, ChangeRewriteFile, ChangeRewriteOutcome, Refusal, SNIPPET_MAX_BYTES, Selector,
};

pub(super) fn change_call(call: &Call, change: Change) -> Settled {
    match change {
        Change::Rename(rename) => {
            let request = ChangeRename {
                target: rename.symbol.at(rename.line),
                new_name: rename.new_name,
                apply: rename.writing.apply,
                accept_gaps: rename.writing.accept_gaps,
            };
            serving::change_rename(call, &request, &rename.folder.open())
        }
        Change::Move(args) => serving::change_move(
            call,
            &ChangeMove { from: args.from, to: args.to, apply: args.writing.apply, accept_gaps: args.writing.accept_gaps },
            &args.folder.open(),
        ),
        Change::Apply(_) => change_apply_without_plan(call),
        Change::Input(input) => from_input_call(call, input),
        Change::Delete(delete) => change_delete_command(call, delete),
        Change::Rewrite(rewriting) => change_rewrite_call(call, rewriting),
        Change::RewriteFile(args) => serving::change_rewrite_file(
            call,
            &ChangeRewriteFile { file: args.file, scope: args.scope, apply: args.apply, settle: args.settle },
            &args.folder.open(),
        ),
        Change::List(span) => serving::change_action_list(
            call,
            &ChangeActionList { span: span.span },
            &span.folder.open(),
        ),
        Change::Action(args) => serving::change_action(
            call,
            &ChangeAction { span: args.span, action: args.action, apply: args.apply },
            &args.folder.open(),
        ),
        Change::Imports(args) => serving::change_imports(
            call,
            &ChangeImports { file: args.file, apply: args.apply },
            &args.folder.open(),
        ),
        Change::Recover(recover) => {
            let request = ChangeRecover { receipt: recover.receipt };
            serving::change_recover(call, &request, &recover.folder.open())
        }
    }
}

/// A change whose edits standard input holds.
fn from_input_call(call: &Call, input: FromInput) -> Settled {
    match input {
        FromInput::Replace(replace) => change_replace_call(call, replace),
        FromInput::Batch(batch) => change_batch_call(call, batch),
    }
}

fn change_delete_command(call: &Call, delete: Delete) -> Settled {
    let target = match delete_target(delete.target, delete.line) {
        Ok(target) => target,
        Err(reason) => {
            let outcome = ChangeDeleteOutcome::Refused {
                refusal: Refusal::ChangeRefused { why: ChangeRefusal::DeleteNotAllowed { reason } },
            };
            return call.settle(&outcome, text::change_effect);
        }
    };
    let request = ChangeDelete { target, apply: delete.writing.apply, accept_gaps: delete.writing.accept_gaps };
    serving::change_delete(call, &request, &delete.folder.open())
}

fn delete_target(target: Selector, line: Option<std::num::NonZeroU32>) -> Result<Selector, String> {
    match (target, line) {
        (Selector::Symbol { file, name, .. }, line) => Ok(Selector::Symbol { file, name, line }),
        (Selector::File { file }, None) => Ok(Selector::File { file }),
        (Selector::File { .. }, Some(_)) => Err("--line applies only to a symbol target".to_owned()),
        _ => Err("delete accepts only a symbol or whole file target".to_owned()),
    }
}

/// One `change replace` from its command line: the new text is read from standard input, and a text
/// that cannot be read is refused before any file is looked at.
fn change_replace_call(call: &Call, replace: Replace) -> Settled {
    match stdin_text::read(SNIPPET_MAX_BYTES) {
        Ok(text) => {
            let request = ChangeReplace { target: replace.symbol.at(replace.line), text, apply: replace.apply };
            serving::change_replace(call, &request, &replace.folder.open())
        }
        Err(fault) => call.settle(
            &ChangeReplaceOutcome::Refused {
                refusal: Refusal::ChangeRefused { why: ChangeRefusal::ReplacementNotRead { reason: fault.to_string() } },
            },
            text::change_replace,
        ),
    }
}

/// One `change batch` from its command line: the edits are read from standard input in the block
/// form, and input that does not read is refused before any file is looked at.
fn change_batch_call(call: &Call, batch: Batch) -> Settled {
    let edits = stdin_text::read(BATCH_MAX_BYTES)
        .map_err(|fault| fault.to_string())
        .and_then(|text| batch_form::edits(&text));
    match edits {
        Ok(edits) => serving::change_batch(
            call,
            &ChangeBatch { edits, apply: batch.apply, partial: batch.partial },
            &batch.folder.open(),
        ),
        Err(reason) => call.settle(
            &ChangeBatchOutcome::Refused { refusal: Refusal::ChangeRefused { why: ChangeRefusal::BatchNotRead { reason } } },
            text::change_batch,
        ),
    }
}

/// `change apply` on the command line, which carries no plan. The plan comes from `--request -`,
/// so the answer is refused before any workspace is opened.
fn change_apply_without_plan(call: &Call) -> Settled {
    let outcome: ChangeApplyOutcome = Outcome::Refused {
        refusal: Refusal::ChangeRefused {
            why: ChangeRefusal::MalformedPlan { reason: "change apply reads its plan from --request -".to_owned() },
        },
    };
    call.settle(&outcome, text::change_apply)
}

/// One `change rewrite` from its command line. A pattern that the contract refuses is named before
/// any workspace is opened.
fn change_rewrite_call(call: &Call, rewriting: Rewriting) -> Settled {
    match rewriting.request() {
        Ok(request) => serving::change_rewrite(call, &request, &rewriting.matching.folder.open()),
        Err(error) => call.settle(
            &ChangeRewriteOutcome::Refused {
                refusal: Refusal::ChangeRefused { why: ChangeRefusal::PatternNotAdmitted { reason: error.to_string() } },
            },
            text::change_rewrite,
        ),
    }
}

#[cfg(test)]
mod delete_target_tests {
    use super::delete_target;
    use code_contract::{Selector, SymbolName, WorkspacePath};
    use std::num::NonZeroU32;

    #[test]
    fn a_line_selects_a_symbol_but_cannot_narrow_a_file() {
        let file = WorkspacePath::parse("src/lib.rs").expect("a path");
        let symbol = Selector::Symbol {
            file: file.clone(),
            name: SymbolName::new(vec!["helper".to_owned()]).expect("a name"),
            line: None,
        };
        assert_eq!(
            delete_target(symbol, NonZeroU32::new(12)).expect("symbol line"),
            Selector::Symbol {
                file: file.clone(),
                name: SymbolName::new(vec!["helper".to_owned()]).expect("a name"),
                line: NonZeroU32::new(12),
            }
        );
        let whole_file = Selector::File { file };
        assert_eq!(
            delete_target(whole_file.clone(), None).expect("whole file"),
            whole_file
        );
        assert_eq!(
            delete_target(
                Selector::File { file: WorkspacePath::parse("src/lib.rs").expect("path") },
                NonZeroU32::new(12)
            ),
            Err("--line applies only to a symbol target".to_owned())
        );
    }
}
