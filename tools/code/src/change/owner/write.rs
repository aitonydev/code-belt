//! The transitions of a planned change, one path at a time. Each existing file is compared with
//! its digest and mode again right before its transition, so a save between paths stops the change
//! instead of being overwritten. The first stopped path ends the transitions that follow.

use code_contract::WorkspacePath;

use super::super::receipt::staging_name;
use super::super::target::{Replace, Root, Target};
use super::prepare::Planned;

/// Opens the target of a write, which must still have the permission bits that the plan read.
fn open_at_mode(root: &Root, file: &WorkspacePath, mode: u32) -> Result<Target, Stop> {
    let current = Target::open(root, file).map_err(|fault| Stop::Failed(fault.reason()))?;
    if current.mode() != mode {
        return Err(Stop::Changed);
    }
    Ok(current)
}

/// Why one write did not happen.
pub(super) enum Stop {
    /// The file changed after the plan read it.
    Changed,
    /// The write failed, or the file could no longer be written, with the reason.
    Failed(String),
    /// The target cannot be exchanged on this platform or filesystem.
    Unsupported(String),
    /// The write landed, but the displaced staging file could not be settled.
    Published(String),
    /// The caller stopped the change before this write.
    Cancelled,
}

impl Stop {
    pub(super) fn reason(&self) -> String {
        match self {
            Self::Changed => "it changed after the plan read it, so the change stopped here".to_owned(),
            Self::Failed(reason) | Self::Unsupported(reason) | Self::Published(reason) => reason.clone(),
            Self::Cancelled => "the change was stopped before this path changed".to_owned(),
        }
    }
}

/// The write that stopped the writes, and the file it was for.
pub(super) struct Blocked {
    pub(super) file: WorkspacePath,
    pub(super) stop: Stop,
}

/// The paths changed in order, the transition that stopped them when one did, and the folders that
/// the change created and that remain.
pub(super) struct Writes {
    pub(super) applied: Vec<WorkspacePath>,
    pub(super) blocked: Option<Blocked>,
    made: Vec<WorkspacePath>,
}

impl Writes {
    /// Whether the change left the workspace as it found it: no path and no folder changed.
    pub(super) const fn changed_nothing(&self) -> bool {
        self.applied.is_empty() && self.made.is_empty()
    }
}

/// Creates the folders that the created files need, then writes each path in order. When no path
/// changed, the folders it created are removed again, so a stopped change leaves nothing behind.
pub(super) fn write_each(
    root: &Root,
    planned: &[Planned],
    folders: &[WorkspacePath],
    receipt: &str,
    stop: &dyn Fn() -> bool,
) -> Writes {
    let mut writes = write_files(root, planned, folders, receipt, stop);
    if writes.applied.is_empty() {
        writes
            .made
            .retain(|folder| root.remove_folder(folder) != Ok(true));
    }
    writes
}

fn write_files(root: &Root, planned: &[Planned], folders: &[WorkspacePath], receipt: &str, stop: &dyn Fn() -> bool) -> Writes {
    if let Err((folder, replace)) = root.make_folders(folders) {
        let mut made: Vec<_> = folders
            .iter()
            .take_while(|made| **made != folder)
            .cloned()
            .collect();
        made.reverse();
        return Writes { applied: Vec::new(), blocked: Some(Blocked { file: folder, stop: stopped(replace) }), made };
    }
    let made: Vec<_> = folders.iter().rev().cloned().collect();
    let mut applied = Vec::with_capacity(planned.len());
    for (index, item) in planned.iter().enumerate() {
        let written = write_one(root, item, index, receipt, stop);
        // A write that published before its staging file failed to settle still changed the path.
        if written
            .as_ref()
            .map_or_else(|stop| matches!(stop, Stop::Published(_)), |()| true)
        {
            applied.push(item.file.clone());
        }
        if let Err(reason) = written {
            return Writes { applied, blocked: Some(Blocked { file: item.file.clone(), stop: reason }), made };
        }
    }
    Writes { applied, blocked: None, made }
}

fn write_one(root: &Root, item: &Planned, index: usize, receipt: &str, stop: &dyn Fn() -> bool) -> Result<(), Stop> {
    if stop() {
        return Err(Stop::Cancelled);
    }
    let staging = staging_name(receipt, index);
    let write = match (
        &item.before,
        item.digest,
        item.before_mode,
        &item.after,
        item.after_mode,
    ) {
        (Some(_), Some(digest), Some(mode), Some(after), _) => {
            open_at_mode(root, &item.file, mode)?.replace(after.as_bytes(), &staging, &digest, &|| {})
        }
        (Some(_), Some(digest), Some(mode), None, None) => {
            open_at_mode(root, &item.file, mode)?.remove(&staging, &digest, mode, &|| {})
        }
        (None, None, None, Some(after), Some(mode)) => root.create(&item.file, after.as_bytes(), mode, &staging),
        _ => {
            return Err(Stop::Failed(
                "the planned file states do not agree".to_owned(),
            ));
        }
    };
    write.map_err(stopped)
}

fn stopped(replace: Replace) -> Stop {
    match replace {
        Replace::Changed => Stop::Changed,
        Replace::Failed(reason) => Stop::Failed(reason),
        Replace::Unsupported(reason) => Stop::Unsupported(reason),
        Replace::Published(reason) => Stop::Published(reason),
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
