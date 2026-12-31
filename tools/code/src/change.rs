//! A change: its plan, the check that it joins no two symbols, and the commit that writes the
//! plan through one owner and verifies it. A change restores nothing: a failed change keeps its
//! edits and its receipt, and its outcome says which files hold them.

use std::path::Path;

use code_contract::{ChangeDone, ChangePlan, ChangeRefusal, Refusal, WorkspacePath};

use crate::Ending;

mod admit;
mod baseline;
mod batch;
mod black;
mod brief_folders;
pub(crate) use brief_folders::BriefPlaces;
mod check;
mod compiler_output;
mod compose;
mod delete;
mod diagnostics;
#[cfg(test)]
mod edit_fixtures;
mod edits;
#[cfg(unix)]
mod file_move;
mod isort;
#[cfg(unix)]
pub(crate) use file_move::{Moves, folder_resolution};
pub(crate) use isort::Isort;
mod layout;
pub(crate) use layout::{Edited, Formatter};
mod locks;
mod maven_format;
mod name;
mod owner;
mod passes;
mod process;
mod receipt;
mod recovery;
mod replace;
mod replace_format;
mod rewrite;
mod ruff_format;
mod rule_file;
mod rust_imports;
mod rust_scope;
mod splice;
pub(crate) use splice::offset;
mod target;
pub(crate) use target::MAX_BYTES;
mod trimmed;
mod typescript;

pub(crate) use check::Check;

pub(crate) fn semantic_rewrite_refusal() -> Refusal {
    refused(ChangeRefusal::UnsupportedWriter {
        reason: "the host cannot condition a semantic rewrite on its resolution inputs".to_owned(),
    })
}

impl crate::Code {
    /// Plans a file move and its import repairs, or applies and verifies them when requested.
    pub(crate) fn change_move(
        &self,
        request: &code_contract::ChangeMove,
        stop: impl Fn() -> bool,
    ) -> code_contract::ChangeMoveOutcome {
        let mut planned = crate::question::settled(self.preview_move(request, &stop));
        let is_judged = matches!(planned, ait_core::Outcome::Answered { .. });
        let Some(plan) = plan_of(&mut planned, request.accept_gaps) else {
            return planned;
        };
        if !request.apply || !(is_judged || request.accept_gaps) {
            return planned;
        }
        let plan = plan.clone();
        move_applied(self.change_apply(&code_contract::ChangeApply { plan }, stop))
    }
}

impl crate::Code {
    /// The plan of a move: the server's for every language. rust-analyzer owns the Rust module
    /// tree; for TypeScript, tsrs gives the edits and Code Belt checks them over the projected tree.
    fn preview_move(
        &self,
        request: &code_contract::ChangeMove,
        stop: &dyn Fn() -> bool,
    ) -> Result<code_contract::ChangeMoveOutcome, Ending> {
        use crate::provider::Language;
        if self.workspace.join(request.from.as_str()).is_dir() {
            return self.folder_move(&request.from, &request.to, stop);
        }
        match Language::of(Path::new(request.from.as_str())) {
            Some(language @ (Language::Rust | Language::Python | Language::Go | Language::Java)) => {
                self.module_move(language, &request.from, &request.to, stop)
            }
            _ => preview_move(self, request, stop),
        }
    }
}

/// The plan of a planned move, with what its request accepts written into the intent.
const fn plan_of(outcome: &mut code_contract::ChangeMoveOutcome, accepted: bool) -> Option<&mut ChangePlan> {
    let (ait_core::Outcome::Answered { value: ait_core::Effected::Planned { plan }, .. }
    | ait_core::Outcome::Incomplete { value: ait_core::Effected::Planned { plan }, .. }) = outcome
    else {
        return None;
    };
    if let Some(code_contract::ChangeIntent::Move { accept_gaps, .. }) = plan.intent.as_mut() {
        *accept_gaps = accepted;
    }
    Some(plan)
}

fn move_applied(outcome: code_contract::ChangeApplyOutcome) -> code_contract::ChangeMoveOutcome {
    match outcome {
        ait_core::Outcome::Answered { value, coverage } => {
            ait_core::Outcome::Answered { value: ait_core::Effected::Applied { done: value }, coverage }
        }
        ait_core::Outcome::Incomplete { value, coverage } => {
            ait_core::Outcome::Incomplete { value: ait_core::Effected::Applied { done: value }, coverage }
        }
        ait_core::Outcome::Refused { refusal } => ait_core::Outcome::Refused { refusal },
        ait_core::Outcome::Unavailable { missing } => ait_core::Outcome::Unavailable { missing },
        ait_core::Outcome::Cancelled {} => ait_core::Outcome::Cancelled {},
    }
}

#[cfg(unix)]
fn preview_move(
    code: &crate::Code,
    request: &code_contract::ChangeMove,
    stop: &dyn Fn() -> bool,
) -> Result<code_contract::ChangeMoveOutcome, Ending> {
    let paths = (&request.from, &request.to);
    let edits = |unread: &[WorkspacePath]| {
        let mut edits = code.typescript_move_edits(paths.0, paths.1, stop)?;
        let (components, read) = code.component_move_edits(paths, unread, stop)?;
        edits.extend(components);
        edits.sort_by(|left, right| (left.span.file(), left.span.start()).cmp(&(right.span.file(), right.span.start())));
        Ok((edits, read))
    };
    file_move::preview(code.workspace(), paths, &edits, stop).map(file_move::MovePlan::outcome)
}

#[cfg(not(unix))]
fn preview_move(
    _code: &crate::Code,
    _request: &code_contract::ChangeMove,
    _stop: &dyn Fn() -> bool,
) -> Result<code_contract::ChangeMoveOutcome, Ending> {
    Err(refused(ChangeRefusal::UnsupportedWriter {
        reason: "this platform cannot inspect move targets without following links".to_owned(),
    })
    .into())
}

pub(crate) use batch::{Piece, Side, applied, inserted, line_counts, overlapping, refused as edit_refused, swapped};
pub(crate) use compose::{changed_lines, compose, edited_text};
pub(crate) use delete::deleting;
pub(crate) use edits::{Texts, plan, texts, texts_for_edits};
pub(crate) use name::{is_identifier, refuse_a_taken_name, spelled};
pub(crate) use owner::{Settled, commit, compiled_language, grammar_language};
pub(crate) use passes::{Passed, settle, settle_rules};
pub(crate) use receipt::Receipts;
pub(crate) use recovery::{Recovery, recover};
pub(crate) use replace::{Replacing, declaration_node, replacing};
pub(crate) use replace_format::{FormatTarget, format_deleting, format_replacing, replaced_format};
pub(crate) use rewrite::plan_rewrite;
pub(crate) use rule_file::Rules as NativeRules;
pub(crate) use rust_imports::unused_imports;
pub(crate) use trimmed::trimmed_edit;
pub(crate) use typescript::is_angular;

pub(crate) fn read_file_state(root: &Path, file: &WorkspacePath) -> Result<(String, u32), Ending> {
    let root = target::Root::open(root).map_err(owner::root_refusal)?;
    let target = target::Target::open(&root, file).map_err(|fault| owner::target_refusal(file, fault))?;
    Ok((target.text().to_owned(), target.mode()))
}

/// Refuses a path where a file already is, or that a change could not create.
pub(crate) fn require_absent(root: &Path, file: &WorkspacePath) -> Result<(), Ending> {
    let root = target::Root::open(root).map_err(owner::root_refusal)?;
    root.require_absent(file)
        .map_err(|fault| owner::target_refusal(file, fault).into())
}

/// The longest part of what a failed check printed that a refusal holds: its end.
const OUTPUT_TAIL: usize = 2000;

/// The refusal of a change.
pub(crate) const fn refused(why: ChangeRefusal) -> Refusal {
    Refusal::ChangeRefused { why }
}

/// The refusal of a plan that does not hold together.
pub(crate) fn malformed(reason: &str) -> Refusal {
    refused(ChangeRefusal::MalformedPlan { reason: reason.to_owned() })
}

/// Commits a plan with the receipts of this machine, as an applied change does. The one owner
/// `commit` decides everything; this only reads the receipts it needs, and returns what it returns.
pub(crate) fn commit_with_receipts(root: &Path, plan: &ChangePlan, stop: &dyn Fn() -> bool) -> Result<Settled, Ending> {
    let receipts = Receipts::from_env()?;
    commit(root, plan, &receipts, stop, || Ok(()))
}

/// The outcome of a change that is only planned: it names the files that the plan covers, and it
/// writes nothing, so it carries no gap.
pub(crate) fn planned_outcome<G, R>(plan: ChangePlan) -> ait_core::Outcome<ait_core::Effected<ChangePlan, ChangeDone>, G, R> {
    let population = u32::try_from(plan.files.len()).unwrap_or(u32::MAX);
    ait_core::Outcome::settle(ait_core::Effected::Planned { plan }, population, Vec::new())
}
