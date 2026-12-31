//! The staging names that an interrupted admission left in a digest folder. A name whose process has
//! ended is removed when the next admission runs. A name whose process still runs is kept, since it may
//! be in use. Existence is checked with a signal of zero, which the operating system does not deliver.

use std::ffi::CStr;
use std::os::fd::OwnedFd;

use rustix::fs::{AtFlags, Dir, unlinkat};
use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process};

use super::super::AdmissionError;
use super::store_error;

/// Removes each staging name whose process has ended. Any other name is left as it is.
pub(super) fn clear_ended(folder: &OwnedFd) -> Result<(), AdmissionError> {
    for entry in Dir::read_from(folder).map_err(store_error)? {
        let entry = entry.map_err(store_error)?;
        let name: &CStr = entry.file_name();
        if stage_pid(name.to_bytes()).is_some_and(ended) {
            unlinkat(folder, name, AtFlags::empty()).map_err(store_error)?;
        }
    }
    Ok(())
}

/// The process id that a staging name carries: `.stage-<pid>-<attempt>`.
fn stage_pid(name: &[u8]) -> Option<Pid> {
    let rest = name.strip_prefix(b".stage-")?;
    let (pid, _attempt) = std::str::from_utf8(rest).ok()?.split_once('-')?;
    Pid::from_raw(pid.parse().ok()?)
}

/// Whether no process has `pid`. A process that runs, even another user's, is not ended.
fn ended(pid: Pid) -> bool {
    test_kill_process(pid).is_err_and(|error| error == Errno::SRCH)
}
