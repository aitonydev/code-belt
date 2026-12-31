//! Admission of a plan as data. A plan names the files it edits, the digest of each file's bytes
//! when it was read, and its edits. Admission checks that they hold together before any file is
//! read for a write; it reads no file itself.

use std::collections::BTreeSet;

use code_contract::{ChangePlan, Edit, FileChange, PlannedFile, Refusal, WorkspacePath};

use super::malformed;

/// One file of an admitted plan: its digest as the plan states it, and its edits in plan order.
#[derive(Debug)]
pub(crate) struct AdmittedFile {
    pub(crate) file: WorkspacePath,
    pub(crate) digest: blake3::Hash,
    pub(crate) edits: Vec<Edit>,
}

/// Admits the files and edits of a plan. It refuses a plan that edits no file, names a file twice,
/// gives a digest that is not a digest, or has an edit in a file that the plan does not list.
pub(crate) fn admit(plan: &ChangePlan) -> Result<Vec<AdmittedFile>, Refusal> {
    if plan.files.is_empty() && plan.file_changes.is_empty() {
        return Err(malformed("the plan edits no file"));
    }
    let mut files = listed_files(&plan.files)?;
    for edit in &plan.edits {
        edited_file(&mut files, edit)?.edits.push(edit.clone());
    }
    let mut changed_paths = BTreeSet::new();
    for change in &plan.file_changes {
        admit_change(&files, change, &mut changed_paths)?;
    }
    Ok(files)
}

fn listed_files(planned: &[PlannedFile]) -> Result<Vec<AdmittedFile>, Refusal> {
    let mut files = Vec::with_capacity(planned.len());
    for item in planned {
        if files
            .iter()
            .any(|admitted: &AdmittedFile| admitted.file == item.file)
        {
            return Err(malformed(&format!("the plan names {} twice", item.file)));
        }
        let digest = blake3::Hash::from_hex(&item.digest).map_err(|_| {
            malformed(&format!(
                "the digest of {} is not a BLAKE3 digest",
                item.file
            ))
        })?;
        files.push(AdmittedFile { file: item.file.clone(), digest, edits: Vec::new() });
    }
    Ok(files)
}

fn edited_file<'a>(files: &'a mut [AdmittedFile], edit: &Edit) -> Result<&'a mut AdmittedFile, Refusal> {
    files
        .iter_mut()
        .find(|admitted| &admitted.file == edit.span.file())
        .ok_or_else(|| {
            malformed(&format!(
                "an edit names {}, which the plan does not list",
                edit.span.file()
            ))
        })
}

fn admit_change(
    files: &[AdmittedFile],
    change: &FileChange,
    changed_paths: &mut BTreeSet<WorkspacePath>,
) -> Result<(), Refusal> {
    match change {
        FileChange::Delete { file } => admit_delete(files, file, changed_paths),
        FileChange::Create { file, .. } => admit_create(files, file, changed_paths),
        FileChange::Rename { from, to } => admit_rename(files, from, to, changed_paths),
    }
}

fn admit_delete(
    files: &[AdmittedFile],
    file: &WorkspacePath,
    changed_paths: &mut BTreeSet<WorkspacePath>,
) -> Result<(), Refusal> {
    let Some(admitted) = files.iter().find(|admitted| &admitted.file == file) else {
        return Err(malformed(&format!(
            "the delete names {file}, which the plan does not list"
        )));
    };
    if !admitted.edits.is_empty() {
        return Err(malformed(&format!(
            "the plan both edits and deletes {file}"
        )));
    }
    claim_path(changed_paths, file)
}

fn admit_create(
    files: &[AdmittedFile],
    file: &WorkspacePath,
    changed_paths: &mut BTreeSet<WorkspacePath>,
) -> Result<(), Refusal> {
    if files.iter().any(|admitted| &admitted.file == file) {
        return Err(malformed(&format!(
            "the create destination {file} is also listed as an existing file"
        )));
    }
    claim_path(changed_paths, file)
}

fn admit_rename(
    files: &[AdmittedFile],
    from: &WorkspacePath,
    to: &WorkspacePath,
    changed_paths: &mut BTreeSet<WorkspacePath>,
) -> Result<(), Refusal> {
    if from == to {
        return Err(malformed("the rename source and destination are the same"));
    }
    if !files.iter().any(|admitted| &admitted.file == from) {
        return Err(malformed(&format!(
            "the rename source {from} has no listed prior digest"
        )));
    }
    if files.iter().any(|admitted| &admitted.file == to) {
        return Err(malformed(&format!(
            "the rename destination {to} is also listed as an existing file"
        )));
    }
    if !changed_paths.insert(from.clone()) || !changed_paths.insert(to.clone()) {
        return Err(malformed("a file path is changed more than once"));
    }
    Ok(())
}

fn claim_path(changed_paths: &mut BTreeSet<WorkspacePath>, file: &WorkspacePath) -> Result<(), Refusal> {
    if changed_paths.insert(file.clone()) {
        Ok(())
    } else {
        Err(malformed(&format!("the plan changes {file} twice")))
    }
}

#[cfg(test)]
#[path = "admit_tests.rs"]
mod tests;
