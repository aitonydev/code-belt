//! `change recover`: restores the prior path states that a receipt kept. A path that still holds the
//! post-change state is restored; one already in its prior state is skipped. Any other state refuses
//! the whole recovery before the first write. Staging files are removed only when their bytes match
//! the receipt.

use std::path::Path;

use code_contract::{ChangeGap, ChangeRefusal, Recovered, Refusal, WorkspacePath};

use super::owner::{root_refusal, target_refusal};
use super::receipt::{Kept, Receipts, recover_staging_name, staging_name};
use super::refused;
use super::target::{Replace, Root, Target};
use crate::Ending;

/// A recovery that finished or stopped part way: what it put back, how many files its receipt names,
/// and a gap for each file that it did not put back.
pub(crate) struct Recovery {
    pub(crate) done: Recovered,
    pub(crate) population: u32,
    pub(crate) gaps: Vec<ChangeGap>,
}

/// What the recovery does with one file of the receipt, decided before any write.
enum Step {
    Restore(Restore),
    Skip { file: WorkspacePath },
}

/// A file that still holds what the change wrote, with the earlier bytes that the receipt kept.
struct Restore {
    file: WorkspacePath,
    before: Option<String>,
    after: Option<String>,
    bytes: Option<Vec<u8>>,
    before_mode: Option<u32>,
    after_mode: Option<u32>,
}

/// Puts back one receipt. Every file is read and compared before the first write, so a file that
/// changed since the change refuses the whole recovery, and nothing is written. A file that changes
/// after that read is not put back: its gap names it, the later files are not put back either, and
/// the receipt is kept. `before_publish` runs after each file is read and before it is published;
/// production passes a no-op.
pub(crate) fn recover(
    root: &Path,
    receipts: &Receipts,
    id: &str,
    stop: &dyn Fn() -> bool,
    before_publish: &dyn Fn(),
) -> Result<Recovery, Ending> {
    Ending::check_stop(stop)?;
    let manifest = receipts.manifest(id)?;
    manifest.admit_recovery(root)?;
    let root_fd = Root::open(root).map_err(root_refusal)?;
    let steps = manifest
        .files
        .iter()
        .enumerate()
        .map(|(index, kept)| step(&root_fd, receipts, id, index, kept))
        .collect::<Result<Vec<_>, Ending>>()?;
    let mut skipped = Vec::new();
    let pending = steps
        .into_iter()
        .enumerate()
        .filter_map(|(index, step)| match step {
            Step::Restore(restore) => Some((index, restore)),
            Step::Skip { file } => {
                skipped.push(file);
                None
            }
        });
    let (restored, mut gaps) = put_back(&root_fd, id, pending, stop, before_publish);
    if gaps.is_empty() {
        gaps.extend(remove_folders(&root_fd, &manifest.folders));
    }
    Ok(Recovery {
        done: Recovered { receipt: id.to_owned(), restored, skipped },
        population: u32::try_from(manifest.files.len()).unwrap_or(u32::MAX),
        gaps,
    })
}

/// Puts back each file in the order of its receipt. After the first file that is not put back, no
/// later file is written: each gets a gap that names that first reason.
fn put_back(
    root: &Root,
    id: &str,
    mut pending: impl Iterator<Item = (usize, Restore)>,
    stop: &dyn Fn() -> bool,
    before_publish: &dyn Fn(),
) -> (Vec<WorkspacePath>, Vec<ChangeGap>) {
    let mut restored = Vec::new();
    let mut gaps = Vec::new();
    while let Some((index, restore)) = pending.next() {
        let staging = recover_staging_name(id, index);
        let written = if stop() {
            Err(Replace::Failed("the recovery was stopped".to_owned()))
        } else {
            let folders = restore
                .before
                .as_ref()
                .map_or(Ok(()), |_| root.restore_folders(&restore.file));
            folders.and_then(|()| write_back(root, &restore, &staging, before_publish))
        };
        let file = restore.file;
        let Some(failure) = written
            .err()
            .map(|fault| failed_put_back(file.clone(), fault))
        else {
            restored.push(file);
            continue;
        };
        restored.extend(failure.restored);
        gaps.push(failure.gap);
        gaps.extend(pending.map(|(_, rest)| ChangeGap::Unresolved { file: rest.file, reason: failure.later_reason.clone() }));
        break;
    }
    (restored, gaps)
}

/// Removes the folders that the change created, children first, once every file is back. A folder
/// that now holds files the change did not write is kept, with its gap.
fn remove_folders(root: &Root, folders: &[WorkspacePath]) -> Vec<ChangeGap> {
    folders
        .iter()
        .rev()
        .filter_map(|folder| {
            let reason = match root.remove_folder(folder) {
                Ok(true) => return None,
                Ok(false) => {
                    "the change created this folder, and it now holds files that the change did not write, so it was kept"
                        .to_owned()
                }
                Err(fault) => fault.reason(),
            };
            Some(ChangeGap::Unresolved { file: folder.clone(), reason })
        })
        .collect()
}

/// Reads one file of the receipt and decides what its recovery does, or refuses the recovery.
fn step(root: &Root, receipts: &Receipts, id: &str, index: usize, kept: &Kept) -> Result<Step, Ending> {
    let file = WorkspacePath::parse(&kept.file).map_err(|_| unknown(id))?;
    clear_leftovers(root, &file, id, index, kept)?;
    let now = root
        .read_state(&file)
        .map_err(|fault| target_refusal(&file, fault))?;
    if matches_after(now.as_ref(), kept) {
        let bytes = kept
            .before
            .as_ref()
            .map(|_| receipts.kept_bytes(id, kept))
            .transpose()?;
        return Ok(Step::Restore(Restore {
            file,
            before: kept.before.clone(),
            after: kept.after.clone(),
            bytes,
            before_mode: kept.before_mode,
            after_mode: kept.after_mode,
        }));
    }
    if matches_before(now.as_ref(), kept) {
        return Ok(Step::Skip { file });
    }
    Err(Refusal::SnapshotChanged { file }.into())
}

fn matches_after(now: Option<&(Vec<u8>, u32)>, kept: &Kept) -> bool {
    match (now, &kept.after) {
        (None, None) => true,
        (Some((bytes, mode)), Some(after)) => {
            blake3::hash(bytes).to_hex().as_str() == after && kept.after_mode.is_none_or(|expected| expected == *mode)
        }
        _ => false,
    }
}

fn matches_before(now: Option<&(Vec<u8>, u32)>, kept: &Kept) -> bool {
    match (now, &kept.before) {
        (None, None) => true,
        (Some((bytes, mode)), Some(before)) => {
            blake3::hash(bytes).to_hex().as_str() == before && kept.before_mode.is_none_or(|expected| expected == *mode)
        }
        _ => false,
    }
}

/// Removes the staging files that an interrupted change or recovery left beside the file of one receipt
/// entry, when each holds bytes that the receipt names. Such a file cannot block the recovery, and the
/// bytes it holds are known. Any other staging file under those names may hold a save, so it is kept,
/// and the recovery is refused before the first write.
fn clear_leftovers(root: &Root, file: &WorkspacePath, id: &str, index: usize, kept: &Kept) -> Result<(), Ending> {
    let known: Vec<blake3::Hash> = [&kept.before, &kept.after]
        .into_iter()
        .flatten()
        .filter_map(|hex| blake3::Hash::from_hex(hex).ok())
        .collect();
    for name in [staging_name(id, index), recover_staging_name(id, index)] {
        root.unlink_staged(file, &name, &known)
            .map_err(|fault| target_refusal(file, fault))?;
    }
    Ok(())
}

/// The reason given when a file that holds other bytes than the change wrote is not put back.
const NOT_PUT_BACK: &str = "it changed since the change, so it was not put back";

struct PutBackFailure {
    gap: ChangeGap,
    restored: Option<WorkspacePath>,
    later_reason: String,
}

fn failed_put_back(file: WorkspacePath, fault: Replace) -> PutBackFailure {
    let published = matches!(fault, Replace::Published(_));
    let reason = fault.reason(NOT_PUT_BACK);
    let later_reason = format!("not put back after an earlier stop: {reason}");
    let (gap, restored) = if published {
        (
            ChangeGap::StagingUnsettled { file: file.clone(), reason },
            Some(file),
        )
    } else {
        (ChangeGap::Unresolved { file, reason }, None)
    };
    PutBackFailure { gap, restored, later_reason }
}

/// Puts back one file by exchange against the receipt's digest.
fn write_back(root: &Root, restore: &Restore, staging: &str, before_publish: &dyn Fn()) -> Result<(), Replace> {
    let file = &restore.file;
    let states = (
        restore.before.as_deref(),
        restore.after.as_deref(),
        restore.bytes.as_deref(),
        restore.before_mode,
    );
    match states {
        (None, Some(after), None, _) => {
            let (target, expected) = expected_target(root, file, after)?;
            target.remove(
                staging,
                &expected,
                restore.after_mode.unwrap_or_else(|| target.mode()),
                before_publish,
            )
        }
        (Some(_), None, Some(bytes), Some(mode)) => {
            before_publish();
            root.create(file, bytes, mode, staging)
        }
        (Some(_), Some(after), Some(bytes), _) => {
            let (target, expected) = expected_target(root, file, after)?;
            target.replace(bytes, staging, &expected, before_publish)
        }
        _ => Err(Replace::Failed(
            "the receipt has inconsistent file states".to_owned(),
        )),
    }
}

/// The target of a receipt's file, with the digest that the receipt expects it to hold.
fn expected_target(root: &Root, file: &WorkspacePath, after: &str) -> Result<(Target, blake3::Hash), Replace> {
    let expected = blake3::Hash::from_hex(after).map_err(|_| Replace::Changed)?;
    let target = Target::open(root, file).map_err(|fault| Replace::Failed(fault.reason()))?;
    Ok((target, expected))
}

fn unknown(id: &str) -> Ending {
    refused(ChangeRefusal::ReceiptUnknown { receipt: id.to_owned() }).into()
}

#[cfg(test)]
#[path = "recovery_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/process/internal/change_recovery.rs"]
mod process;
