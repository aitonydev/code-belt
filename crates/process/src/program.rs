//! Programs that a tool starts by full path only after their bytes are checked: the store of pinned releases, the legacy Gates layout and the admission of an
//! operator executable. Nothing here uses the network; `ait-release` fetches and unpacks a
//! release and hands the program to [`Store::admit_release`].

mod identity;
mod operator;

use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use ait_core::program::{Platform, ReleaseFile, ToolPin, accepted_pins, expected_version};
use sha2::{Digest, Sha256 as Sha256Hasher};

pub use operator::{AdmissionError, AdmittedExecutable, OperatorExecutable};

const PROGRAM_DIGEST_FILE: &str = ".ait-program.sha256";
const LEGACY_DIGEST_FILE: &str = ".gates-program.sha256";

/// Where a program and the record of its digest are.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Layout {
    Shared,
    /// The store that Gates had before. Its record does not name the release, so its bytes are
    /// always read.
    Gates,
}

impl Layout {
    const fn digest_file(self) -> &'static str {
        match self {
            Self::Shared => PROGRAM_DIGEST_FILE,
            Self::Gates => LEGACY_DIGEST_FILE,
        }
    }

    fn record(self, release: &ReleaseFile, program_digest: String) -> String {
        match self {
            Self::Shared => digest_record(release, &program_digest),
            Self::Gates => program_digest,
        }
    }
}

/// Resolves verified programs by full path in one admitted store.
#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
    legacy: Option<PathBuf>,
}

/// Why the store could not supply a program that is safe to start.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProgramError {
    /// No release is installed for the pin and platform.
    Absent,
    /// The bytes or verification record of the installed program changed.
    Changed,
    /// An installed file exists but could not be read. It is neither used nor removed.
    Unreadable { path: PathBuf, kind: io::ErrorKind },
    /// A verified legacy program could not be adopted into the shared store.
    Migration(String),
    /// The executable did not report its expected version.
    Identity(String),
}

impl fmt::Display for ProgramError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Absent => f.write_str("the pinned program is not installed"),
            Self::Changed => f.write_str("the installed program or its digest record has changed"),
            Self::Unreadable { path, kind } => {
                write!(f, "could not read {}: {kind}", path.display())
            }
            Self::Migration(reason) => write!(f, "could not adopt the installed program: {reason}"),
            Self::Identity(reason) => f.write_str(reason),
        }
    }
}

/// One verified executable and the first line it reports for `--version`.
#[derive(Clone, Debug)]
pub struct ResolvedProgram {
    pub path: PathBuf,
    pub reported_version: String,
}

impl Store {
    /// The folder that holds this store.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Opens an explicitly supplied store. The caller admits an absolute folder.
    #[must_use]
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), legacy: None }
    }

    /// Derives the standard shared location and the previous Gates store from this user's
    /// data directory. A checked legacy executable is adopted once, on first access.
    #[must_use]
    pub fn default_location() -> Option<Self> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))?;
        let base = std::path::absolute(base).ok()?;
        Some(Self { root: base.join("ait-tools/programs"), legacy: Some(base.join("ait-gates/tools")) })
    }

    /// The folder that holds the files of one package release, such as a language server that runs on
    /// Node. Nothing checks them here: whoever starts the package checks what it holds.
    #[must_use]
    pub fn package(&self, name: &str, version: &str) -> PathBuf {
        self.root.join("packages").join(name).join(version)
    }

    /// Publishes the folder of one package release at once: `fill` writes it in a private folder on the
    /// store's own disk. A package that is there already stays, and nothing is filled.
    pub fn admit_package(
        &self,
        name: &str,
        version: &str,
        fill: impl FnOnce(&Path) -> io::Result<PathBuf>,
    ) -> io::Result<(PathBuf, bool)> {
        let place = self.package(name, version);
        if place.is_dir() {
            return Ok((place, false));
        }
        let staging = staging_at(&place)?;
        let filled = fill(staging.path())?;
        match fs::rename(filled, &place) {
            // Another install was first.
            Err(_) if place.is_dir() => Ok((place, false)),
            Err(error) => Err(error),
            Ok(()) => Ok((place, true)),
        }
    }

    /// The installed program of a pin, with the bytes that were installed. Nothing is started: a
    /// program is started from this path. Its bytes are read only when its file has changed since
    /// its digest was recorded.
    pub fn verified_path(&self, pin: &ToolPin, platform: Platform) -> Result<PathBuf, ProgramError> {
        let release = pin.files().get(&platform).ok_or(ProgramError::Absent)?;
        let filename = filename(release).ok_or(ProgramError::Absent)?;
        let place = self.place(pin, release);
        let program = place.join(filename);
        match verify(&program, release, Layout::Shared) {
            Ok(()) => return Ok(program),
            Err(ProgramError::Absent) if accepted_pins().any(|known| known == pin) => {}
            Err(error) => return Err(error),
        }
        let old_root = self.legacy.as_ref().unwrap_or(&self.root);
        let old = old_root
            .join(pin.name().as_str())
            .join(pin.version())
            .join(&release.sha256().as_str()[..16])
            .join(filename);
        verify(&old, release, Layout::Gates)?;
        if self.legacy.is_none() {
            return Ok(old);
        }
        Self::adopt(&old, &place, release, filename).map_err(|error| ProgramError::Migration(error.to_string()))?;
        Ok(program)
    }

    /// The installed program and the version that it reports, for a check of an installation. It
    /// starts the program.
    pub fn resolve(&self, pin: &ToolPin, platform: Platform) -> Result<ResolvedProgram, ProgramError> {
        let path = self.verified_path(pin, platform)?;
        let reported_version = identity::check(&path, expected_version(pin)).map_err(ProgramError::Identity)?;
        Ok(ResolvedProgram { path, reported_version })
    }

    fn place(&self, pin: &ToolPin, release: &ReleaseFile) -> PathBuf {
        self.root
            .join(pin.name().as_str())
            .join(pin.version())
            .join(release.sha256().as_str())
    }

    fn adopt(program: &Path, place: &Path, release: &ReleaseFile, filename: &OsStr) -> io::Result<()> {
        let digest = read_receipt(&program.with_file_name(LEGACY_DIGEST_FILE))?;
        let staging = staging_at(place)?;
        let staged = staging.path().join(filename);
        fs::hard_link(program, &staged).or_else(|error| {
            if error.kind() == io::ErrorKind::CrossesDevices {
                fs::copy(program, &staged).map(|_| ())
            } else {
                Err(error)
            }
        })?;
        write_receipt(staging.path(), release, &digest)?;
        verify(&staged, release, Layout::Shared).map_err(|error| io::Error::other(error.to_string()))?;
        publish(staging.path(), place, release, filename)
    }

    /// A private folder beside the place of this release, on the store's own disk, where a
    /// download and its unpacked program wait. It is removed when dropped.
    pub fn scratch(&self, pin: &ToolPin, platform: Platform) -> io::Result<tempfile::TempDir> {
        let release = pin
            .files()
            .get(&platform)
            .ok_or_else(|| io::Error::other("the pin has no release file for the platform"))?;
        staging_at(&self.place(pin, release))
    }

    /// Places the program that `ait-release` unpacked from the release of this pin, with its
    /// digest record, as the verified program of the pin: staged in the store, made executable
    /// and published once, so that a reader sees the whole folder or nothing.
    pub fn admit_release(&self, pin: &ToolPin, platform: Platform, unpacked: &Path) -> io::Result<PathBuf> {
        let release = pin
            .files()
            .get(&platform)
            .ok_or_else(|| io::Error::other("the pin has no release file for the platform"))?;
        let filename = filename(release).ok_or_else(|| io::Error::other("the pinned program has no file name"))?;
        let place = self.place(pin, release);
        let staging = staging_at(&place)?;
        let staged = staging.path().join(filename);
        fs::rename(unpacked, &staged).or_else(|error| {
            if error.kind() == io::ErrorKind::CrossesDevices {
                fs::copy(unpacked, &staged).map(|_| ())
            } else {
                Err(error)
            }
        })?;
        make_executable(&staged)?;
        write_receipt(staging.path(), release, &file_digest(&staged)?)?;
        publish(staging.path(), &place, release, filename)?;
        Ok(place.join(filename))
    }
}

fn filename(release: &ReleaseFile) -> Option<&OsStr> {
    Path::new(release.program()).file_name()
}

fn make_executable(program: &Path) -> io::Result<()> {
    let mut permissions = fs::metadata(program)?.permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(program, permissions)
}

fn staging_at(place: &Path) -> io::Result<tempfile::TempDir> {
    let parent = place
        .parent()
        .ok_or_else(|| io::Error::other("program has no store folder"))?;
    fs::create_dir_all(parent)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix(".install-");
    #[cfg(unix)]
    builder.permissions(fs::Permissions::from_mode(0o700));
    builder.tempdir_in(parent)
}

/// Serializes publishers at the version folder. Readers see the complete directory or a refusal.
fn publish(staging: &Path, place: &Path, release: &ReleaseFile, filename: &OsStr) -> io::Result<()> {
    let parent = place
        .parent()
        .ok_or_else(|| io::Error::other("program has no store folder"))?;
    let lock = File::open(parent)?;
    lock.lock()?;
    match verify(&place.join(filename), release, Layout::Shared) {
        Ok(()) => Ok(()),
        Err(ProgramError::Changed) => {
            fs::remove_dir_all(place)?;
            fs::rename(staging, place)
        }
        Err(error @ ProgramError::Unreadable { .. }) => Err(io::Error::other(error.to_string())),
        Err(_) => fs::rename(staging, place),
    }
}

fn verify(program: &Path, release: &ReleaseFile, layout: Layout) -> Result<(), ProgramError> {
    let metadata = fs::symlink_metadata(program).map_err(|error| read_failure(program, &error))?;
    if !metadata.is_file() {
        return Err(ProgramError::Changed);
    }
    let receipt = program.with_file_name(layout.digest_file());
    let record = read_receipt(&receipt).map_err(|error| read_failure(&receipt, &error))?;
    if layout == Layout::Shared && record.starts_with(&digest_record(release, "")) && unchanged_since(&receipt, &metadata) {
        return Ok(());
    }
    let hash = file_digest(program).map_err(|error| read_failure(program, &error))?;
    (record == layout.record(release, hash))
        .then(|| renew(&receipt, program, &metadata))
        .ok_or(ProgramError::Changed)
}

/// Makes the receipt newer than the program whose bytes were just read, so that the next caller
/// does not read them again. A second hard link or a change of mode moves the change time of a
/// program and leaves its bytes. A store that cannot be written keeps its receipt, and each caller
/// reads the bytes.
fn renew(receipt: &Path, program: &Path, read: &fs::Metadata) {
    let unchanged = fs::symlink_metadata(program)
        .is_ok_and(|now| (now.ino(), now.ctime(), now.ctime_nsec()) == (read.ino(), read.ctime(), read.ctime_nsec()));
    if unchanged && let Ok(metadata) = fs::symlink_metadata(receipt) {
        // The system moves the change time of a file at every change of its mode, also to the same one.
        let _ = fs::set_permissions(receipt, metadata.permissions());
    }
}

/// Whether the program is the file whose digest the receipt records. The system sets the change
/// time of a file at each write, rename and change of its mode, and no call sets it back.
fn unchanged_since(receipt: &Path, program: &fs::Metadata) -> bool {
    fs::symlink_metadata(receipt)
        .is_ok_and(|receipt| (program.ctime(), program.ctime_nsec()) <= (receipt.ctime(), receipt.ctime_nsec()))
}

/// Names what a failed read of an installed file means. A missing file, or a path under a file
/// that is no folder, is absent when its folder is missing too, and changed otherwise. A record that is not in the form we write is a mismatch
/// that a reinstall repairs. Any other failure is reported and the install is kept, because a read
/// that fails proves nothing about the bytes.
fn read_failure(path: &Path, error: &io::Error) -> ProgramError {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory if path.parent().is_some_and(Path::exists) => {
            ProgramError::Changed
        }
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ProgramError::Absent,
        io::ErrorKind::InvalidData => ProgramError::Changed,
        kind => ProgramError::Unreadable { path: path.to_owned(), kind },
    }
}

fn read_receipt(path: &Path) -> io::Result<String> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || !matches!(metadata.len(), 64 | 129) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the program digest record is malformed",
        ));
    }
    let mut text = String::new();
    File::open(path)?.take(130).read_to_string(&mut text)?;
    Ok(text)
}

fn digest_record(release: &ReleaseFile, program_digest: &str) -> String {
    format!("{} {program_digest}", release.sha256().as_str())
}

fn write_receipt(folder: &Path, release: &ReleaseFile, program_digest: &str) -> io::Result<()> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    options
        .open(folder.join(PROGRAM_DIGEST_FILE))?
        .write_all(digest_record(release, program_digest).as_bytes())
}

/// The SHA-256 of a file in lower-case hexadecimal.
pub fn file_digest(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256Hasher::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let bytes = buffer
            .get(..read)
            .ok_or_else(|| io::Error::other("read exceeded its buffer"))?;
        hasher.update(bytes);
    }
    Ok(hex(hasher.finalize().as_slice()))
}

/// Writes digest bytes in lowercase hexadecimal, two digits a byte.
pub(crate) fn hex(digest: &[u8]) -> String {
    use std::fmt::Write;
    digest
        .iter()
        .fold(String::with_capacity(digest.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}
