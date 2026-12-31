//! The temporary folder of a keeper. A keeper outlives the caller that started it, and the folder
//! that the caller's `TMPDIR` names may be deleted with the caller. Every later server would then
//! fail in what it writes there: `gopls` loads no package. So each keeper has a folder of its own.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

/// The folder under the cache that holds the temporary folder of each keeper.
const FOLDERS: &str = "code-belt/temporary";

/// The temporary folder of the keeper in `keeper`; `None` where the user has no cache folder.
pub(super) fn folder_of(keeper: &Path) -> Option<PathBuf> {
    let digest = blake3::hash(keeper.as_os_str().as_encoded_bytes()).to_hex();
    crate::cache::cache_home()
        .filter(|cache| cache.is_absolute())
        .map(|cache| cache.join(FOLDERS).join(&digest[..16]))
}

/// The temporary folder that a running keeper made. Dropping it deletes the folder.
pub(in crate::session) struct Temporary(Option<PathBuf>);

impl Temporary {
    /// Makes the folder of the keeper in `keeper`, empty, when this process was started with it as
    /// its `TMPDIR`. A keeper that a person started by hand keeps the folder that they chose.
    ///
    /// Only the keeper that holds the socket of `keeper` may call this: the folder that a killed
    /// keeper left is deleted first.
    pub(in crate::session) fn make(keeper: &Path) -> io::Result<Self> {
        let chosen = std::env::var_os("TMPDIR");
        let own = folder_of(&keeper.canonicalize()?).filter(|own| chosen.as_deref() == Some(OsStr::new(own)));
        if let Some(folder) = &own {
            remove(folder)?;
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(folder)?;
        }
        Ok(Self(own))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if let Some(folder) = &self.0 {
            let _ = remove(folder);
        }
    }
}

fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
