//! Runs the pinned Fallow for `dead-code` on the workspace. Fallow exits with a failure code when it
//! finds an issue, so the report is read whatever the exit status is.

use std::path::Path;

use crate::conventions::run::{fallow, no_report};

/// The report that Fallow prints on standard output. `Err` names why none was given.
pub(super) fn dead_code(program: &Path, root: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    let exit = fallow(
        program,
        &["dead-code", "--format", "json", "--no-cache"],
        root,
        stop,
    )?;
    if exit.stdout.is_empty() {
        return Err(no_report(&exit.stderr));
    }
    Ok(exit.stdout)
}
