//! What the command line serves beside its questions: the contract as the host reads it, the keeper
//! of kept sessions, the answers to a request on standard input, and `code-belt serve`.

use std::process::ExitCode;
use std::rc::Rc;

use crate::{Code, SessionPolicy};
use ait_cli::mcp::Served;
use ait_cli::{Answer, Call, Cancellation, Settled, Tool, answer};
use code_contract::{
    Ask, CanDeleteMany, ChangeAction, ChangeActionList, ChangeApply, ChangeBatch, ChangeDelete, ChangeImports, ChangeMove,
    ChangeRecover, ChangeRename, ChangeReplace, ChangeRewrite, ChangeRewriteFile, Find, Match, Probe, ProbeRuntime, Reach,
    Refs, Refusal, SessionStatus, SessionStop, Setup, Show, Unused, Uses,
};

use super::asking::settle_ask;
use super::commands::{ask, session_status, session_stop};
use super::questions::{
    admit, in_workspace, reply, settle_can_delete_many, settle_find, settle_match, settle_probe, settle_reach, settle_show,
    settle_unused, settle_uses,
};
use super::{Folder, Workspace};
use crate::cli::declared;
use crate::cli::text;

/// The contract of Code Belt as the host serves it. `code-belt can-delete` asks `refs` and expects no
/// reference, so it is a second reading of `refs` and no operation of its own.
pub(crate) fn tool() -> Tool {
    Tool::from_contract(&code_contract::generated::contract(), ait_cli::build!())
        .reading("code-belt can-delete", "code-belt refs")
        .lacking(crate::missing_servers)
        .naming_its_ending()
        .describe_section("evidence", declared::evidence)
}

/// The command line of `code-belt keep`. It takes no option of its own, so a call that asks for help
/// or gives anything else ends as every call of the host ends it, before a keeper starts.
fn keeper_command() -> clap::Command {
    clap::Command::new("keep")
        .bin_name("code-belt keep")
        .about("Run the keeper of kept sessions until it is idle")
}

/// `code-belt keep` is the keeper of kept sessions. Code Belt starts it itself for a caller that asks
/// with `--sessions kept`; it is no operation of the contract, so it has no command of its own
/// in `Arguments`, and `code-belt serve` is the same. Clap reads its words first.
pub(crate) fn keeper() -> ExitCode {
    if let Err(error) = keeper_command().try_get_matches_from(std::env::args_os().skip(1)) {
        return ait_cli::clap_ending(&error);
    }
    // An interrupt or a termination signal starts the drain of the keeper (`crate::keep`).
    let stop = Cancellation::default();
    stop.watch_signals();
    match crate::keep(&|| stop.is_cancelled()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(ait_core::CLIENT_FAILURE_EXIT)
        }
    }
}

pub(super) fn settle_setup(call: &Call, request: &Setup, opened: &Result<Code, Refusal>) -> Settled {
    let outcome = in_workspace(opened, |code| code.setup(request));
    call.settle(&outcome, text::setup)
}

// One binding per workspace operation. Ordinary changes also name the
// renderer for their Code method. Questions retain their own expectations.
macro_rules! bindings {
    ($($request:ident($options:ident) => $handler:ident $(, $render:ident)?;)+) => {
        $($(
            pub(super) fn $handler(call: &Call, request: &$request, opened: &Result<Code, Refusal>) -> Settled {
                let outcome = in_workspace(opened, |code| code.$handler(request, || call.cancelled().is_cancelled()));
                call.settle(&outcome, text::$render)
            }
        )?)+

        pub(crate) fn answers() -> Vec<Answer<'static>> {
            vec![
                $(answer::<$request, $options>(|call, request, options| $handler(call, &request, &options.open())),)+
                answer::<Refs, Workspace>(|call, request, workspace| ask(call, &request, workspace, false)),
                answer::<ProbeRuntime, Folder>(|call, request, folder| super::runtime::settle(call, &request, folder.workspace.as_deref())),
                answer::<Ask, Folder>(|call, request, _| settle_ask(call, &request)),
                answer::<SessionStatus, Folder>(|call, _, _| session_status(call)),
                answer::<SessionStop, Folder>(|call, _, folder| session_stop(call, folder.workspace.as_deref())),
            ]
        }

        pub(crate) fn served() -> Served<'static> {
            let here = super::commands::current_folder();
            let opened = Rc::new(admit(here.clone(), SessionPolicy::Call));
            Served::new(&code_contract::generated::contract(), env!("CARGO_PKG_VERSION"))
                $(.op({
                    let workspace = Rc::clone(&opened);
                    move |call: &Call, request: $request| $handler(call, &request, &workspace)
                }))+
                .op(move |call: &Call, request: Refs| reply(call, &request, &opened, &here, false))
                .op(|call: &Call, request: ProbeRuntime| super::runtime::settle(call, &request, None))
                .op(|call: &Call, request: Ask| settle_ask(call, &request))
                .op(|call: &Call, _: SessionStatus| session_status(call))
                .op(|call: &Call, _: SessionStop| session_stop(call, None))
                .command(super::spoken::NAME, super::spoken::DESCRIPTION, super::spoken::speak)
                .instructions(super::spoken::INSTRUCTIONS)
        }
    };
}

bindings! {
    Find(Workspace) => settle_find;
    Show(Workspace) => settle_show;
    Uses(Workspace) => settle_uses;
    Reach(Workspace) => settle_reach;
    Unused(Workspace) => settle_unused;
    Match(Folder) => settle_match;
    Probe(Workspace) => settle_probe;
    CanDeleteMany(Workspace) => settle_can_delete_many;
    Setup(Folder) => settle_setup;
    ChangeRename(Workspace) => change_rename, change_effect;
    ChangeActionList(Folder) => change_action_list, change_action_list;
    ChangeAction(Folder) => change_action, change_effect;
    ChangeImports(Folder) => change_imports, change_effect;
    ChangeDelete(Folder) => change_delete, change_effect;
    ChangeMove(Folder) => change_move, change_effect;
    ChangeApply(Folder) => change_apply, change_apply;
    ChangeRecover(Folder) => change_recover, change_recover;
    ChangeReplace(Folder) => change_replace, change_replace;
    ChangeBatch(Folder) => change_batch, change_batch;
    ChangeRewrite(Folder) => change_rewrite, change_rewrite;
    ChangeRewriteFile(Folder) => change_rewrite_file, change_rewrite;
}
