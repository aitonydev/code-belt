//! Installs the release of a pin: the download, its digest and size checked before anything is
//! unpacked, the one program of the archive, and its admission to the store.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use ait_core::program::{ArchiveForm, InstallToolsGap, InstalledTool, Platform, ReleaseFile, Sha256, ToolPin};
use ait_process::program::{ProgramError, Store, file_digest};
use flate2::read::GzDecoder;

use crate::Fetch;

/// Installs a checked archive, or returns the existing verified program without fetching.
pub fn install(store: &Store, pin: &ToolPin, platform: Platform, fetch: &dyn Fetch) -> Result<InstalledTool, InstallToolsGap> {
    let release = pin
        .files()
        .get(&platform)
        .ok_or_else(|| InstallToolsGap::NoFileForPlatform { tool: pin.name().clone(), platform })?;
    match store.verified_path(pin, platform) {
        Ok(path) => return Ok(installed(pin, &path, false)),
        Err(ProgramError::Absent | ProgramError::Changed) => {}
        Err(error) => return Err(download_failed(pin, release, &error)),
    }
    let scratch = store
        .scratch(pin, platform)
        .map_err(|error| download_failed(pin, release, &error))?;
    let unpacked = unpack(pin, release, fetch, scratch.path())?;
    let path = store
        .admit_release(pin, platform, &unpacked)
        .map_err(|error| download_failed(pin, release, &error))?;
    Ok(installed(pin, &path, true))
}

/// Downloads the release into the scratch folder, compares its digest before anything is
/// unpacked, and unpacks the one program of the archive.
#[expect(
    clippy::expect_used,
    reason = "a digest of sha2 in lowercase hexadecimal is the form that Sha256 admits"
)]
fn unpack(
    pin: &ToolPin,
    release: &ReleaseFile,
    fetch: &dyn Fetch,
    scratch: &Path,
) -> Result<std::path::PathBuf, InstallToolsGap> {
    let archive = scratch.join("release.partial");
    let digest =
        download(fetch, release.url(), release.bytes(), &archive).map_err(|reason| download_failed(pin, release, &reason))?;
    if digest != release.sha256().as_str() {
        return Err(InstallToolsGap::DigestDiffers {
            tool: pin.name().clone(),
            expected: release.sha256().clone(),
            found: Sha256::new(digest).expect("SHA-256 output has a valid contract form"),
        });
    }
    let filename = Path::new(release.program())
        .file_name()
        .ok_or_else(|| program_missing(pin, release))?;
    let program = scratch.join(filename);
    let found = extract_program(&archive, release, &program).map_err(|error| download_failed(pin, release, &error))?;
    if found {
        Ok(program)
    } else {
        Err(program_missing(pin, release))
    }
}

/// Names the pin, address and refused reason in a download gap.
fn download_failed(pin: &ToolPin, release: &ReleaseFile, reason: &dyn fmt::Display) -> InstallToolsGap {
    InstallToolsGap::DownloadFailed { tool: pin.name().clone(), url: release.url().to_owned(), reason: reason.to_string() }
}

/// Names the pin and expected member when an archive omits its program.
fn program_missing(pin: &ToolPin, release: &ReleaseFile) -> InstallToolsGap {
    InstallToolsGap::ProgramMissing { tool: pin.name().clone(), program: release.program().to_owned() }
}

/// Writes a release into its partial file and gives its SHA-256. It reads at most one byte
/// more than the pin allows, so a longer file is refused without being downloaded whole.
pub(crate) fn download(fetch: &dyn Fetch, url: &str, bytes: u64, target: &Path) -> Result<String, String> {
    let source = fetch.open(url)?;
    let mut file = File::create(target).map_err(|error| error.to_string())?;
    let total = io::copy(&mut source.take(bytes.saturating_add(1)), &mut file).map_err(|error| error.to_string())?;
    match total.cmp(&bytes) {
        std::cmp::Ordering::Greater => Err(format!(
            "release file exceeds its pinned size of {bytes} bytes"
        )),
        std::cmp::Ordering::Less => Err(format!(
            "release file has {total} bytes, expected {bytes} bytes"
        )),
        std::cmp::Ordering::Equal => file_digest(target).map_err(|error| error.to_string()),
    }
}

/// Extracts only the named regular file without asking an archive to unpack its paths.
fn extract_program(archive: &Path, release: &ReleaseFile, target: &Path) -> io::Result<bool> {
    match release.form() {
        ArchiveForm::TarGz => extract_tar_gz(archive, release.program(), target),
        ArchiveForm::Zip => extract_zip(archive, release.program(), target),
    }
}

/// Copies the exact regular tar member into the staging file without using its path for writes.
fn extract_tar_gz(archive: &Path, program: &str, target: &Path) -> io::Result<bool> {
    let source = File::open(archive)?;
    let mut archive = tar::Archive::new(GzDecoder::new(source));
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.header().entry_type().is_file() && entry.path()?.as_ref() == Path::new(program) {
            let mut file = File::create(target)?;
            io::copy(&mut entry, &mut file)?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Copies the exact regular zip member into the staging file without unpacking other members.
fn extract_zip(archive: &Path, program: &str, target: &Path) -> io::Result<bool> {
    let source = File::open(archive)?;
    let mut archive = zip::ZipArchive::new(source).map_err(io::Error::other)?;
    let mut entry = match archive.by_name(program) {
        Ok(entry) if entry.is_file() => entry,
        Ok(_) | Err(zip::result::ZipError::FileNotFound) => return Ok(false),
        Err(error) => return Err(io::Error::other(error)),
    };
    let mut file = File::create(target)?;
    io::copy(&mut entry, &mut file)?;
    Ok(true)
}

fn installed(pin: &ToolPin, path: &Path, fetched: bool) -> InstalledTool {
    InstalledTool {
        name: pin.name().clone(),
        version: pin.version().to_owned(),
        path: path.to_string_lossy().into_owned(),
        fetched,
    }
}
