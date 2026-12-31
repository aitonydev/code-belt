//! The reads before a write: each existing file is read through its folder and checked against its
//! digest; absent destinations are checked before they are created. The resulting transitions and
//! prior bytes and modes are recorded before the first write.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;

use code_contract::{ChangePlan, ChangeRefusal, FileChange, Refusal, WorkspacePath};

use super::super::admit::AdmittedFile;
use super::super::receipt::{self, Kept, Manifest, Receipt, Receipts};
use super::super::splice;
use super::super::target::{Root, Target};
use super::super::{Texts, refused};
use super::target_refusal;

/// One planned file as it was read, with the text that its edits give it.
pub(super) struct Planned {
    pub(super) file: WorkspacePath,
    pub(super) before: Option<String>,
    pub(super) digest: Option<blake3::Hash>,
    pub(super) before_mode: Option<u32>,
    pub(super) after: Option<String>,
    pub(super) after_mode: Option<u32>,
}

pub(super) fn read_planned(root: &Root, files: &[AdmittedFile], file_changes: &[FileChange]) -> Result<Vec<Planned>, Refusal> {
    let mut planned = files
        .iter()
        .map(|admitted| read_listed(root, admitted, file_changes))
        .collect::<Result<Vec<_>, Refusal>>()?;
    for change in file_changes {
        match change {
            FileChange::Delete { .. } => {}
            FileChange::Create { file, contents, mode } => {
                root.require_absent(file)
                    .map_err(|fault| target_refusal(file, fault))?;
                planned.push(Planned {
                    file: file.clone(),
                    before: None,
                    digest: None,
                    before_mode: None,
                    after: Some(contents.clone()),
                    after_mode: Some(mode.bits()),
                });
            }
            FileChange::Rename { from, to } => add_rename(root, &mut planned, from, to)?,
        }
    }
    Ok(planned)
}

/// Reads one admitted file as the plan names it, and gives it the text that its edits produce.
fn read_listed(root: &Root, admitted: &AdmittedFile, file_changes: &[FileChange]) -> Result<Planned, Refusal> {
    let target = open_unchanged(root, &admitted.file, admitted.digest)?;
    let before = target.text().to_owned();
    let before_mode = target.mode();
    let deleted = file_changes
        .iter()
        .any(|change| matches!(change, FileChange::Delete { file } if file == &admitted.file));
    let after = if deleted {
        None
    } else {
        Some(splice::splice(&before, &admitted.file, &admitted.edits)?)
    };
    Ok(Planned {
        file: admitted.file.clone(),
        before: Some(before),
        digest: Some(admitted.digest),
        before_mode: Some(before_mode),
        after,
        after_mode: (!deleted).then_some(before_mode),
    })
}

/// A rename moves the text and the mode of an admitted file to a path that must be absent. The
/// source keeps its prior bytes for the receipt and has no after-state.
fn add_rename(root: &Root, planned: &mut Vec<Planned>, from: &WorkspacePath, to: &WorkspacePath) -> Result<(), Refusal> {
    root.require_absent(to)
        .map_err(|fault| target_refusal(to, fault))?;
    let source = planned
        .iter_mut()
        .find(|item| &item.file == from)
        .ok_or_else(|| super::super::malformed("the rename source has no admitted file"))?;
    if source.before.is_none() {
        return Err(super::super::malformed(
            "the rename source has no prior file",
        ));
    }
    let contents = source
        .after
        .take()
        .ok_or_else(|| super::super::malformed("the rename source is also deleted"))?;
    let mode = source
        .before_mode
        .ok_or_else(|| super::super::malformed("the rename source has no prior mode"))?;
    source.after_mode = None;
    planned.push(Planned {
        file: to.clone(),
        before: None,
        digest: None,
        before_mode: None,
        after: Some(contents),
        after_mode: Some(mode),
    });
    Ok(())
}

/// The file opened for a write, if its bytes still have the digest that the plan was computed on.
fn open_unchanged(root: &Root, file: &WorkspacePath, digest: blake3::Hash) -> Result<Target, Refusal> {
    let target = Target::open(root, file).map_err(|fault| target_refusal(file, fault))?;
    if blake3::hash(target.text().as_bytes()) != digest {
        return Err(Refusal::SnapshotChanged { file: file.clone() });
    }
    Ok(target)
}

/// Compares every planned file with its digest again.
pub(super) fn unchanged(root: &Root, planned: &[Planned]) -> Result<(), Refusal> {
    planned
        .iter()
        .try_for_each(|item| match (item.before.as_ref(), item.digest) {
            (Some(_), Some(digest)) => open_unchanged(root, &item.file, digest).map(|_| ()),
            (None, None) => root
                .require_absent(&item.file)
                .map_err(|fault| target_refusal(&item.file, fault)),
            _ => Err(super::super::malformed(
                "a planned file state is inconsistent",
            )),
        })
}

pub(super) fn texts_of(planned: &[Planned]) -> Texts {
    planned
        .iter()
        .filter_map(|item| match (&item.before, &item.digest, &item.after) {
            (Some(before), Some(digest), Some(_)) => Some((item.file.clone(), (before.clone(), *digest))),
            (None, None, Some(after)) => Some((
                item.file.clone(),
                (after.clone(), blake3::hash(after.as_bytes())),
            )),
            _ => None,
        })
        .collect()
}

pub(super) fn path_aliases(plan: &ChangePlan) -> BTreeMap<WorkspacePath, WorkspacePath> {
    plan.file_changes
        .iter()
        .filter_map(|change| match change {
            FileChange::Rename { from, to } => Some((to.clone(), from.clone())),
            FileChange::Create { .. } | FileChange::Delete { .. } => None,
        })
        .collect()
}

pub(super) fn removed_paths(plan: &ChangePlan) -> BTreeSet<WorkspacePath> {
    plan.file_changes
        .iter()
        .filter_map(|change| match change {
            FileChange::Delete { file } => Some(file.clone()),
            FileChange::Rename { from, .. } => Some(from.clone()),
            FileChange::Create { .. } => None,
        })
        .collect()
}

/// Creates the receipt and keeps the bytes that each write replaces, then records the manifest.
/// A receipt that cannot be written refuses the change before any file is written.
/// The folders that the files a change creates need, parents first, each once.
pub(super) fn new_folders(root: &Root, planned: &[Planned]) -> Result<Vec<WorkspacePath>, Refusal> {
    let mut folders = BTreeSet::new();
    for item in planned.iter().filter(|item| item.before.is_none()) {
        folders.extend(
            root.missing_folders(&item.file)
                .map_err(|fault| target_refusal(&item.file, fault))?,
        );
    }
    Ok(folders.into_iter().collect())
}

pub(super) fn keep(
    receipts: &Receipts,
    root: &Path,
    plan: &ChangePlan,
    planned: &[Planned],
    folders: &[WorkspacePath],
) -> Result<Receipt, Refusal> {
    let id = receipt::receipt_id(plan).map_err(|error| {
        refused(ChangeRefusal::ReceiptNotWritten { reason: format!("the plan cannot be encoded: {error}") })
    })?;
    let receipt = receipts.create(&id)?;
    match record(&receipt, root, planned, folders) {
        Ok(()) => Ok(receipt),
        Err(reason) => {
            receipt.discard();
            Err(refused(ChangeRefusal::ReceiptNotWritten { reason }))
        }
    }
}

fn record(receipt: &Receipt, root: &Path, planned: &[Planned], folders: &[WorkspacePath]) -> Result<(), String> {
    let files = planned
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let before = item
                .before
                .as_ref()
                .map(|before| {
                    receipt
                        .keep(index, before.as_bytes())
                        .map_err(|error| error.to_string())
                })
                .transpose()?;
            Ok(Kept {
                file: item.file.as_str().to_owned(),
                before: item
                    .before
                    .as_ref()
                    .map(|before| blake3::hash(before.as_bytes()).to_hex().to_string()),
                after: item
                    .after
                    .as_ref()
                    .map(|after| blake3::hash(after.as_bytes()).to_hex().to_string()),
                bytes: before.map(|()| receipt::bytes_name(index)),
                before_mode: item.before_mode,
                after_mode: item.after_mode,
                metadata_recorded: true,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    receipt
        .record(&Manifest::new(
            root,
            receipt.id().to_owned(),
            files,
            folders.to_vec(),
        ))
        .map_err(|error| error.to_string())
}
