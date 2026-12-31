//! How an applied change settles: which planned files hold their edits, what the check said, and
//! the gaps that keep the change from being complete. A passing check verifies only the planned
//! bytes, which readback must still find.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{ChangeDone, ChangeGap, ChangePlan, ChangeRefusal, Recovery, Refusal, Verification, WorkspacePath};

use super::super::check::{Check, Unverified};
use super::super::receipt::Receipt;
use super::super::target::{Root, Target};
use super::prepare::Planned;
use super::write::{Stop, Writes};
use crate::Ending;
use crate::workspace;

/// What a commit settled: the change as it ended, and the gaps that keep it from being complete.
pub(crate) struct Settled {
    pub(crate) done: ChangeDone,
    pub(crate) gaps: Vec<ChangeGap>,
    /// The number of files that the plan named.
    pub(crate) population: u32,
}

pub(super) fn settle(
    root: &Path,
    root_fd: &Root,
    plan: &ChangePlan,
    planned: &[Planned],
    writes: Writes,
    checks: &[Check<'_>],
    receipt: &Receipt,
) -> Settled {
    let unresolved = unresolved(planned, &writes);
    let unsettled = writes
        .blocked
        .as_ref()
        .and_then(|blocked| match &blocked.stop {
            Stop::Published(reason) => Some((&blocked.file, reason)),
            _ => None,
        });
    let verification = match unsettled {
        Some((_, reason)) => Verification::NotRun { reason: reason.clone() },
        None => verification(root, checks, &unresolved),
    };
    let observed = read_back(root_fd, planned);
    let stale = stale_edits(planned, &writes, &observed);
    let verification = match verification {
        Verification::Passed { by, .. } if !stale.is_empty() => Verification::Stale { by },
        other => other,
    };
    let mut gaps = gaps(checks, &unresolved, &verification);
    gaps.extend(unsettled.map(|(file, reason)| ChangeGap::StagingUnsettled { file: file.clone(), reason: reason.clone() }));
    gaps.extend(
        stale
            .into_iter()
            .map(|file| ChangeGap::VerificationStale { file }),
    );
    let done = ChangeDone {
        edits: plan.edits.clone(),
        rewrite_counts: plan.rewrite_counts.clone(),
        not_followed: plan.not_followed.clone(),
        mentions: plan.mentions.clone(),
        applied: writes.applied,
        unresolved: unresolved.iter().map(|(file, _)| file.clone()).collect(),
        snapshot_before: plan.snapshot.clone(),
        snapshot_after: workspace::snapshot_name(&observed.files),
        verification,
        provider: plan.provider.clone(),
        recovery: Recovery { receipt: receipt.id().to_owned() },
    };
    Settled { done, gaps, population: u32::try_from(planned.len()).unwrap_or(u32::MAX) }
}

/// The planned paths that were not changed, each with the reason. The transition that stopped the
/// change gives its own reason, and every later path names it.
fn unresolved(planned: &[Planned], writes: &Writes) -> Vec<(WorkspacePath, String)> {
    planned
        .iter()
        .filter(|item| !writes.applied.contains(&item.file))
        .map(|item| (item.file.clone(), reason_for(&item.file, writes)))
        .collect()
}

fn reason_for(file: &WorkspacePath, writes: &Writes) -> String {
    match &writes.blocked {
        Some(blocked) if &blocked.file == file => blocked.stop.reason(),
        Some(blocked) => format!("not changed after the change stopped at {}", blocked.file),
        None => "it was not changed".to_owned(),
    }
}

/// The checks run only when every planned file was written, and each language has its own. A
/// failure keeps the edits; every check runs, so one answer holds every failure.
fn verification(root: &Path, checks: &[Check<'_>], unresolved: &[(WorkspacePath, String)]) -> Verification {
    if !unresolved.is_empty() {
        return Verification::NotRun { reason: format!("{} planned path(s) were not changed", unresolved.len()) };
    }
    checks
        .iter()
        .map(|check| verified(root, check))
        .reduce(combined)
        .unwrap_or_else(|| Verification::NotRun { reason: "the change has no check".to_owned() })
}

fn verified(root: &Path, check: &Check<'_>) -> Verification {
    match check.verify(root) {
        Ok(existing) => Verification::Passed { by: check.description(), existing },
        Err(Unverified::Failed(Ending::Refused(Refusal::ChangeRefused {
            why: ChangeRefusal::CheckNotRun { check: command, output },
        }))) => Verification::Failed { by: command, output },
        Err(Unverified::FailedBefore(ending)) => Verification::NotRun {
            reason: ending_reason(
                &ending,
                "failed before the change too, with no error that can be compared",
            ),
        },
        Err(Unverified::Failed(ending) | Unverified::Unfinished(ending)) => {
            Verification::NotRun { reason: ending_reason(&ending, "did not finish") }
        }
    }
}

/// The verdict of two checks: two of a kind join, and of two kinds the one that says less of the
/// change is good stands.
fn combined(one: Verification, next: Verification) -> Verification {
    match (one, next) {
        (Verification::NotRun { reason }, Verification::NotRun { reason: more }) => {
            Verification::NotRun { reason: format!("{reason}; {more}") }
        }
        (Verification::Failed { by, output }, Verification::Failed { by: also, output: more }) => {
            Verification::Failed { by: format!("{by}; {also}"), output: format!("{output}\n{more}") }
        }
        (Verification::Passed { by, existing }, Verification::Passed { by: also, existing: more }) => {
            let existing: Vec<String> = existing.into_iter().chain(more).collect();
            let existing = (!existing.is_empty()).then(|| existing.join("; "));
            Verification::Passed { by: format!("{by}; {also}"), existing }
        }
        (one, next) => {
            if doubt(&one) < doubt(&next) {
                next
            } else {
                one
            }
        }
    }
}

const fn doubt(verdict: &Verification) -> u8 {
    match verdict {
        Verification::Passed { .. } => 0,
        Verification::Failed { .. } => 1,
        Verification::NotRun { .. } | Verification::Stale { .. } => 2,
    }
}

/// Why the change is not checked. `check` says what became of a check that did run.
fn ending_reason(ending: &Ending, became: &str) -> String {
    match ending {
        // The refusal of a check says that nothing was written, which is not so after the edits.
        Ending::Refused(Refusal::ChangeRefused { why: ChangeRefusal::CheckNotRun { check, output } }) => {
            format!("`{check}` {became}, so the change is not checked: {output}")
        }
        Ending::Refused(refusal) => refusal.to_string(),
        Ending::Unavailable(missing) => missing.to_string(),
        Ending::Cancelled => "the check was stopped before it ended".to_owned(),
    }
}

fn gaps(checks: &[Check<'_>], unresolved: &[(WorkspacePath, String)], verification: &Verification) -> Vec<ChangeGap> {
    let mut gaps: Vec<ChangeGap> = checks.iter().flat_map(|check| check.gaps.clone()).collect();
    gaps.extend(
        unresolved
            .iter()
            .map(|(file, reason)| ChangeGap::Unresolved { file: file.clone(), reason: reason.clone() }),
    );
    match verification {
        Verification::Passed { .. } | Verification::Stale { .. } => {}
        Verification::Failed { by, output } => {
            gaps.push(ChangeGap::VerificationFailed { check: by.clone(), output: output.clone() });
        }
        Verification::NotRun { reason } => gaps.push(ChangeGap::VerificationNotRun { reason: reason.clone() }),
    }
    gaps
}

struct ReadBack {
    files: BTreeMap<WorkspacePath, blake3::Hash>,
    modes: BTreeMap<WorkspacePath, u32>,
    absent: BTreeSet<WorkspacePath>,
}

fn read_back(root: &Root, planned: &[Planned]) -> ReadBack {
    let mut observed = ReadBack { files: BTreeMap::new(), modes: BTreeMap::new(), absent: BTreeSet::new() };
    for item in planned {
        if item.after.is_none() {
            if root.is_absent(&item.file).ok() == Some(true) {
                observed.absent.insert(item.file.clone());
            }
            continue;
        }
        if let Ok(target) = Target::open(root, &item.file) {
            observed
                .files
                .insert(item.file.clone(), blake3::hash(target.text().as_bytes()));
            observed.modes.insert(item.file.clone(), target.mode());
        }
    }
    observed
}

fn stale_edits(planned: &[Planned], writes: &Writes, observed: &ReadBack) -> Vec<WorkspacePath> {
    planned
        .iter()
        .filter(|item| writes.applied.contains(&item.file))
        .filter(|item| match &item.after {
            Some(after) => {
                observed.files.get(&item.file) != Some(&blake3::hash(after.as_bytes()))
                    || item
                        .after_mode
                        .is_some_and(|mode| observed.modes.get(&item.file) != Some(&mode))
            }
            None => !observed.absent.contains(&item.file),
        })
        .map(|item| item.file.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Check, Verification, verification};

    /// How a change is settled after `check` ran over it.
    fn settled(check: &str) -> Verification {
        let stop = || false;
        let mut run = Check::without_compiler(&stop);
        run.commands = vec![check.split(' ').map(str::to_owned).collect()];
        verification(&std::env::temp_dir(), &[run], &[])
    }

    #[test]
    fn a_check_that_was_stopped_before_its_end_is_not_a_failed_check() {
        // The check prints more than Code Belt reads and is stopped, as one that runs past its time
        // is: it says nothing about the change.
        let stopped = settled("head -c 5000000 /dev/zero");
        assert!(
            matches!(&stopped, Verification::NotRun { reason } if reason.contains("was stopped")),
            "{stopped:?}"
        );
    }

    #[test]
    fn a_check_that_ran_to_its_end_and_failed_is_a_failed_check() {
        let failed = settled("false");
        assert!(matches!(failed, Verification::Failed { .. }), "{failed:?}");
    }

    /// How a change is settled when `false` failed before it and `after` runs over it.
    fn settled_after_a_failure(after: &[&str]) -> Verification {
        let root = std::env::temp_dir();
        let stop = || false;
        let mut run = Check::without_compiler(&stop);
        run.commands = vec![vec!["false".to_owned()]];
        let mut run = run.measured(&root, None);
        run.commands = vec![after.iter().map(|word| (*word).to_owned()).collect()];
        verification(&root, &[run], &[])
    }

    #[test]
    fn a_check_that_failed_the_same_way_before_the_change_says_nothing_about_it() {
        let broken = settled_after_a_failure(&["false"]);
        assert!(
            matches!(&broken, Verification::NotRun { reason } if reason.contains("failed before the change too")),
            "{broken:?}"
        );
    }

    #[test]
    fn a_check_that_failed_before_the_change_does_not_excuse_another() {
        let failed = settled_after_a_failure(&["false", "another"]);
        assert!(matches!(failed, Verification::Failed { .. }), "{failed:?}");
    }
}
