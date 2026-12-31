//! The second snapshot of an answer: the digests of the files as they are now, compared
//! with the digests that were read first.

use std::path::Path;

use code_contract::{Gap, Refusal, WorkspacePath};

use crate::provider::Language;
use crate::workspace;
use crate::workspace::view::{require_same, verify_reads};

use super::ending::Ending;

pub(super) struct WriteInputs(Option<workspace::Digests>);

impl WriteInputs {
    pub(super) fn read(root: &Path, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<Self, Ending> {
        if Language::of(Path::new(file.as_str())) != Some(Language::Rust) {
            return Ok(Self(None));
        }
        let inputs = workspace::capture(root, stop);
        Ending::check_stop(stop)?;
        let mut inputs = inputs.ok_or_else(|| {
            crate::change::malformed(&format!(
                "the workspace input inventory for {file} could not be read"
            ))
        })?;
        combine(&mut inputs, crate::graph::rust_inputs(root, file, stop)?)?;
        Ok(Self(Some(inputs)))
    }

    pub(super) fn seal(
        self,
        root: &Path,
        file: &WorkspacePath,
        edited: String,
        stop: &dyn Fn() -> bool,
    ) -> Result<String, Ending> {
        let Some(inputs) = self.0 else {
            return Ok(edited);
        };
        let current = Self::read(root, file, stop)?;
        let Some(after) = current.0 else {
            return Err(crate::change::malformed("the Rust workspace input inventory was not read").into());
        };
        require_same(&inputs, &after)?;
        let snapshot = workspace::snapshot_name(&inputs);
        Ok(snapshot)
    }
}

pub(crate) fn verify_inputs(
    root: &Path,
    file: &WorkspacePath,
    before: Option<workspace::Digests>,
    stop: &dyn Fn() -> bool,
) -> Result<Option<Gap>, Ending> {
    let after = workspace::capture(root, stop);
    Ending::check_stop(stop)?;
    let (Some(before), Some(after)) = (before, after) else {
        return Ok(Some(crate::answer::no_verdict(
            file.clone(),
            Vec::new(),
            "the complete workspace input inventory could not be verified".to_owned(),
        )));
    };
    require_same(&before, &after)?;
    Ok(None)
}

/// Joins two reads of a workspace only when their overlapping files have the same bytes.
pub(crate) fn combine(known: &mut workspace::Digests, other: workspace::Digests) -> Result<(), Ending> {
    if let Some((file, _)) = other
        .iter()
        .find(|(file, after)| known.get(*file).is_some_and(|before| before != *after))
    {
        return Err(Refusal::SnapshotChanged { file: file.clone() }.into());
    }
    known.extend(other);
    Ok(())
}

/// The name of the second snapshot of the files that were read, or the refusal for the first
/// file that changed since it was read.
pub(crate) fn unchanged(workspace: &Path, read: &workspace::Digests) -> Result<String, Ending> {
    verify_reads(workspace, read)?;
    Ok(workspace::snapshot_name(read))
}
