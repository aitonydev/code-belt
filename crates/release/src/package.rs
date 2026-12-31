//! Installs a package that a registry publishes as one archive, such as a language server that runs
//! on Node: the download, its digest and size checked before anything is unpacked, and every file of it.

use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

use ait_process::program::Store;
use flate2::read::GzDecoder;

use crate::Fetch;
use crate::install::download;

/// One release of a package in the npm registry, whose files lie below `package/` in its archive.
#[derive(Clone, Copy, Debug)]
pub struct Package {
    /// The name in the registry.
    pub name: &'static str,
    /// The exact version.
    pub version: &'static str,
    /// The address of the archive.
    pub url: &'static str,
    /// The SHA-256 of the archive in lower-case hexadecimal.
    pub sha256: &'static str,
    /// The size of the archive.
    pub bytes: u64,
}

/// The Python language server of Code Belt, which checks each file of it before it starts it.
pub const BASEDPYRIGHT: Package = Package {
    name: "basedpyright",
    version: "1.40.3",
    url: "https://registry.npmjs.org/basedpyright/-/basedpyright-1.40.3.tgz",
    sha256: "4909b980a0b0114876f3338afcc2597376a6bf48bd46576efa6d3b51d8fcba8b",
    bytes: 6_253_442,
};

/// The folder of the unpacked package in the store, and whether it was fetched for this call.
pub fn install_package(store: &Store, package: &Package, fetch: &dyn Fetch) -> io::Result<(PathBuf, bool)> {
    store.admit_package(package.name, package.version, |staging| {
        let archive = staging.join("release.partial");
        let digest = download(fetch, package.url, package.bytes, &archive).map_err(io::Error::other)?;
        if digest != package.sha256 {
            return Err(io::Error::other(format!(
                "{} has the digest {digest}, and {} is pinned",
                package.url, package.sha256
            )));
        }
        let unpacked = staging.join("package");
        unpack(&archive, &unpacked)?;
        Ok(unpacked)
    })
}

/// Writes each regular file of the archive below `target`. An entry of another kind, or one that would
/// land elsewhere, refuses the archive.
fn unpack(archive: &Path, target: &Path) -> io::Result<()> {
    let mut archive = tar::Archive::new(GzDecoder::new(File::open(archive)?));
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.header().entry_type().is_dir() {
            continue;
        }
        let path = entry.path()?.into_owned();
        let inside = path
            .strip_prefix("package")
            .ok()
            .filter(|_| entry.header().entry_type().is_file())
            .filter(|path| {
                path.components()
                    .all(|part| matches!(part, Component::Normal(_)))
            })
            .ok_or_else(|| {
                io::Error::other(format!(
                    "the archive holds an unexpected entry {}",
                    path.display()
                ))
            })?;
        let file = target.join(inside);
        fs::create_dir_all(file.parent().unwrap_or(target))?;
        io::copy(&mut entry, &mut File::create_new(file)?)?;
    }
    Ok(())
}
