//! The cache folder of the user, which Code Belt shares for what it may rebuild: the index of each
//! workspace, the build folders of the Rust language server and of the Rust check of a change, and
//! the data folders of jdtls.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

mod sweep;
#[cfg(test)]
#[path = "cache/tests.rs"]
mod tests;
pub(crate) use sweep::measure;
use sweep::{folder_name, sweep};

/// The folder under the cache where Code Belt builds each Rust workspace: the language server builds in
/// the folder itself, and the check of a change in the folder named by [`CHECK_FOLDER`].
const BUILD_FOLDERS: &str = "code-belt/rust-analyzer";
/// The folder inside a workspace's build folder where the Rust check of a change builds. The
/// language server's build state stays outside it, so the two never share a fingerprint.
const CHECK_FOLDER: &str = "check";
/// The file of a build folder that names the workspace root the folder was made for.
const RECORD: &str = "workspace";
/// The most bytes that the build folders may hold together, 10 GiB.
const BUDGET_BYTES: u64 = 10 * 1024 * 1024 * 1024;
/// The folder under the cache where jdtls keeps the index of each workspace. Its own launcher
/// names the folder by the last part of the workspace path, so two projects of the same folder
/// name would share one index.
const JDTLS_FOLDERS: &str = "code-belt/jdtls";
/// The most bytes that the jdtls data folders may hold together, 4 GiB.
const JDTLS_BUDGET_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// The most bytes that the indexes of the workspaces may hold together, 512 MiB.
const INDEX_BUDGET_BYTES: u64 = 512 * 1024 * 1024;
/// A build folder written within this time is kept by the budget, so that a workspace that is in use
/// between two servers does not build everything again.
const RECENT: Duration = Duration::from_mins(10);

/// A folder of the cache that is in use. No sweep removes it until this value is dropped.
#[derive(Debug)]
pub(crate) struct Folder {
    pub(crate) path: PathBuf,
    _in_use: File,
}

/// `$XDG_CACHE_HOME`, else `$HOME/.cache`; `None` when neither is set.
pub(crate) fn cache_home() -> Option<PathBuf> {
    resolve(std::env::var_os("XDG_CACHE_HOME"), std::env::var_os("HOME"))
}
fn resolve(xdg_cache_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    xdg_cache_home
        .map(PathBuf::from)
        .or_else(|| home.map(|home| PathBuf::from(home).join(".cache")))
}
pub(crate) fn outside_workspace(root: &Path, path: &Path) -> Option<PathBuf> {
    let resolved = prospective(path)?;
    (!resolved.starts_with(root)).then_some(resolved)
}
/// Resolves the longest existing prefix without creating any directories.
pub(crate) fn prospective(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return None;
    }
    let (ancestor, resolved) = path
        .ancestors()
        .map(|ancestor| (ancestor, ancestor.canonicalize()))
        .find(|(_, resolved)| {
            !resolved
                .as_ref()
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        })?;
    Some(resolved.ok()?.join(path.strip_prefix(ancestor).ok()?))
}
fn build_path(root: &Path, path: &Path) -> io::Result<PathBuf> {
    outside_workspace(root, path).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the build cache must resolve to a path outside the workspace",
        )
    })
}
/// The build folder of the Rust language server for the workspace at `root`, ready for a start.
/// `None` when neither `XDG_CACHE_HOME` nor `HOME` is set.
///
/// Preparing the folder records `root` in it. It then removes the build folders whose recorded
/// workspace no longer exists, and, while the build folders are over the budget, the least
/// recently written ones of other workspaces. Without that, every temporary workspace that is
/// deleted would leave its build folder in the cache forever.
pub(crate) fn prepare_build_folder(root: &Path) -> io::Result<Option<Folder>> {
    cache_home()
        .map(|cache| prepare_folder_in(&cache.join(BUILD_FOLDERS), root, BUDGET_BYTES))
        .transpose()
}
/// The same folder as it stands, neither prepared nor swept.
pub(crate) fn build_folder_of(root: &Path) -> Option<PathBuf> {
    outside_workspace(
        root,
        &cache_home()?.join(BUILD_FOLDERS).join(folder_name(root)),
    )
}
/// The data folder of jdtls for the workspace at `root`, prepared and swept as a build folder is.
/// `None` when neither `XDG_CACHE_HOME` nor `HOME` is set.
pub(crate) fn prepare_jdtls_folder(root: &Path) -> io::Result<Option<Folder>> {
    cache_home()
        .map(|cache| prepare_folder_in(&cache.join(JDTLS_FOLDERS), root, JDTLS_BUDGET_BYTES))
        .transpose()
}
/// The folder of the index of the workspace at `root`, in the index area `home`.
pub(crate) fn index_folder(home: &Path, root: &Path) -> PathBuf {
    home.join(folder_name(root))
}
/// The same folder, prepared and swept as a build folder is.
pub(crate) fn prepare_index_folder(home: &Path, root: &Path) -> io::Result<Folder> {
    prepare_folder_in(home, root, INDEX_BUDGET_BYTES)
}
/// The build folder of the Rust check of a change in the workspace at `root`, ready for a build.
/// It is the check folder inside the workspace's build folder, so preparing it sweeps the area
/// exactly as a server start does. `None` when neither `XDG_CACHE_HOME` nor `HOME` is set.
pub(crate) fn prepare_check_folder(root: &Path) -> io::Result<Option<Folder>> {
    prepare_build_folder(root)?
        .map(|folder| Ok(Folder { path: build_path(root, &folder.path.join(CHECK_FOLDER))?, ..folder }))
        .transpose()
}
/// Makes the folder and marks it as in use by a shared lock on its record, which a sweep needs
/// alone. A sweep that removed the folder while this waited for the lock leaves the lock of a file
/// that is gone, so the folder is made again.
fn marked_in_use(folder: &Path) -> io::Result<File> {
    let path = folder.join(RECORD);
    loop {
        fs::create_dir_all(folder)?;
        let record = File::options().create(true).append(true).open(&path);
        let record = match record {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            record => record?,
        };
        record.lock_shared()?;
        let held = record.metadata()?.ino();
        if fs::metadata(&path).is_ok_and(|now| now.ino() == held) {
            return Ok(record);
        }
    }
}
fn prepare_folder_in(area: &Path, root: &Path, budget: u64) -> io::Result<Folder> {
    let parent = build_path(root, area)?;
    let name = folder_name(root);
    let folder = build_path(root, &parent.join(&name))?;
    let in_use = marked_in_use(&folder)?;
    // A root that is not UTF-8 is recorded as empty, which names no workspace, so its folder is
    // never removed here; the disk cap settles it, as it does any folder that names no workspace.
    let record = folder.join(RECORD);
    fs::write(&record, root.to_str().unwrap_or_default())?;
    // The file system gives this write its time, and that is the time of this preparation. Ages
    // are measured against it, so the sweep reads no clock of its own.
    let now = fs::metadata(&record)?.modified()?;
    sweep(&parent, OsStr::new(&name), budget, now);
    Ok(Folder { path: folder, _in_use: in_use })
}
