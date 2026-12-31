//! Where the index of one workspace is kept: one database, in the workspace's own folder of the
//! index area under the user's cache folder. Never inside a checkout. The index is derived, so
//! deleting it loses nothing that a rebuild does not restore.

use std::io;
use std::path::{Path, PathBuf};

use crate::cache::{cache_home, index_folder, outside_workspace};

/// The index folder outside the admitted workspace. Existing symlinks are resolved first.
pub(crate) fn default_home(root: &Path) -> Option<PathBuf> {
    outside_workspace(root, &cache_home()?.join("code-belt/index"))
}

/// The database of one workspace root inside the index folder `home`.
pub(crate) fn database_for(home: &Path, root: &Path) -> PathBuf {
    // Keep the old engine's database, lock and WAL out of the new writer's recovery path.
    index_folder(home, root).join("index-sqlite.db")
}

pub(super) fn resolve_database(path: &Path) -> io::Result<PathBuf> {
    let file = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the index path needs a file name",
        )
    })?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    // SQLite refuses symlinks anywhere in the path. Resolve aliases of the cache folder once,
    // so the database and its locks use the same directory while SQLite still checks the file.
    Ok(parent.canonicalize()?.join(file))
}

#[cfg(test)]
#[path = "../../tests/process/internal/index_location.rs"]
mod process;
