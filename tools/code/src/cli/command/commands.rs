//! The command-line wrappers of the questions. Each reads the options of its command, or the request
//! of standard input, and opens the workspace that the command names. Then it hands the question to
//! the settlers of `questions`.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use crate::{Code, SessionPolicy};
use ait_cli::{Call, Settled};
use code_contract::{CanDeleteMany, Probe, Refs, Refusal, Selector, Setup, Unused, Uses};

use super::changes::change_call;
use super::grammar::{Deleting, Own, ProbeOperation, Session, Targets};
use super::questions::{admit, settle_can_delete_many, settle_match};
use super::show_request::show_request;
use super::{
    Arguments, Declared, Folder, Operation, Workspace, reply, settle_find, settle_probe, settle_reach, settle_show,
    settle_unused, settle_uses,
};
use crate::cli::text;

fn at_line(target: Selector, line: Option<NonZeroU32>) -> Selector {
    match target {
        Selector::Symbol { file, name, .. } => Selector::Symbol { file, name, line },
        _ => target,
    }
}

/// The folder of a question that names no workspace: the folder that the command runs in.
pub(super) fn current_folder() -> PathBuf {
    PathBuf::from(".")
}

impl Folder {
    pub(super) fn open(self) -> Result<Code, Refusal> {
        admit(
            self.workspace.unwrap_or_else(current_folder),
            SessionPolicy::Call,
        )
    }
}

impl Workspace {
    pub(super) fn open(self) -> Result<Code, Refusal> {
        let sessions = self.session_policy();
        admit(self.workspace.unwrap_or_else(current_folder), sessions)
    }
}

pub(crate) fn call(call: &Call, arguments: Arguments) -> Settled {
    match arguments.operation {
        Operation::Refs(referring) => {
            let request = Refs {
                target: at_line(referring.target.selector, referring.target.line),
                expect: referring.expectation.expect,
                usage: referring.chain.usage,
                depth: referring.chain.depth,
            };
            ask(call, &request, referring.target.workspace, false)
        }
        Operation::CanDelete(deleting) => can_delete(call, deleting),
        Operation::CanDeleteMany(Targets { selectors, workspace }) => settle_can_delete_many(
            call,
            &CanDeleteMany { targets: selectors },
            &workspace.open(),
        ),
        Operation::Declared(declared) => call_declared(call, declared),
        Operation::Match(matching) => matching.request().map_or_else(
            |outcome| call.settle(outcome.as_ref(), crate::cli::matching::matched),
            |request| settle_match(call, &request, &matching.matching.folder.open()),
        ),
        Operation::Uses(used) => {
            let request = Uses {
                expect: used.expectation.expect,
                target: at_line(used.target.selector, used.target.line),
                usage: used.chain.usage,
                depth: used.chain.depth,
            };
            settle_uses(call, &request, &used.target.workspace.open())
        }
        Operation::Unused(scope) => settle_unused(
            call,
            &Unused { expect: scope.expectation.expect, scope: scope.scope.path() },
            &scope.workspace.open(),
        ),
        Operation::Probe(probe) => probe.call(call),
        Operation::Change(change) => change_call(call, change),
        Operation::Reach(reaching) => {
            let (request, workspace) = reaching.into_request();
            settle_reach(call, &request, &workspace.open())
        }
        Operation::Own(own) => own_call(call, own),
    }
}

/// The commands about Code Belt itself: `ask`, `session status`, `session stop` and `setup`.
fn own_call(call: &Call, own: Own) -> Settled {
    match own {
        Own::Ask => super::asking::ask_call(call),
        Own::Session(Session::Status) => session_status(call),
        Own::Session(Session::Stop(folder)) => session_stop(call, folder.workspace.as_deref()),
        Own::Setup(setup) => super::serving::settle_setup(call, &Setup { apply: setup.apply }, &setup.folder.open()),
    }
}

/// `session status`: the kept servers of this machine, and the limits of their keeper.
pub(crate) fn session_status(call: &Call) -> Settled {
    call.settle(&crate::session_status(), text::session_status)
}

/// `session stop`: ends the kept session for one workspace and reports its settlement.
pub(crate) fn session_stop(call: &Call, workspace: Option<&Path>) -> Settled {
    let workspace = workspace.unwrap_or_else(|| Path::new("."));
    call.settle(&crate::session_stop(workspace), text::session_stop)
}

impl ProbeOperation {
    fn call(self, call: &Call) -> Settled {
        match self {
            Self::Scope(probing) => {
                let request = Probe { expect: probing.expectation.expect, name: probing.name, scope: probing.scope.path() };
                settle_probe(call, &request, &probing.workspace.open())
            }
            Self::Runtime(runtime) => runtime.call(call),
        }
    }
}

/// One `find` or `show` from its command line.
fn call_declared(call: &Call, declared: Declared) -> Settled {
    match declared {
        Declared::Find(args) => settle_find(call, &args.request(), &args.workspace.open()),
        Declared::Show(shown) => match show_request(&shown) {
            Ok(request) => settle_show(call, &request, &shown.workspace.open()),
            Err(outcome) => call.settle(outcome.as_ref(), crate::cli::declared::show),
        },
    }
}

/// Asks the internal crate one `refs`, from the options or from a request on standard input.
pub(crate) fn ask(call: &Call, request: &Refs, workspace: Workspace, asks_about_deletion: bool) -> Settled {
    let sessions = workspace.session_policy();
    let given = workspace.workspace.unwrap_or_else(current_folder);
    let opened = admit(given.clone(), sessions);
    reply(call, request, &opened, &given, asks_about_deletion)
}

/// `can-delete` from its command line: the whole evidence of one target, or a verdict for each of
/// several, in the order given.
fn can_delete(call: &Call, deleting: Deleting) -> Settled {
    let Deleting { targets: Targets { selectors, workspace }, line } = deleting;
    let mut targets: Vec<_> = selectors
        .into_iter()
        .map(|selector| at_line(selector, line))
        .collect();
    match targets.pop() {
        Some(target) if targets.is_empty() => {
            let request = Refs { target, expect: None, usage: None, depth: None };
            ask(call, &request, workspace, true)
        }
        last => {
            targets.extend(last);
            settle_can_delete_many(call, &CanDeleteMany { targets }, &workspace.open())
        }
    }
}
