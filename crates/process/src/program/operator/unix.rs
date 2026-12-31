//! The descriptor-relative part of operator admission. The store root is resolved once, to a path with
//! no links in it; every folder beneath that resolved path, and every copy, is then opened without
//! following a link and checked through its handle. The resolved path is the one that is verified and
//! the one that runs, so a link that is swapped in later cannot redirect either of them.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::path::{Component, Path, PathBuf};

use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat, fstat, linkat, mkdirat, open, openat, unlinkat};
use rustix::io::Errno;
use rustix::process::geteuid;
use sha2::{Digest, Sha256 as Hasher};

use super::super::hex;
use super::{AdmissionError, OperatorExecutable};

mod stale;

/// The largest executable that is admitted. A larger file is refused, never truncated.
const SIZE_LIMIT: u64 = 512 * 1024 * 1024;
/// The folder of admitted executables, beneath the store.
const OPERATOR_FOLDER: &str = "operator";
/// The file name of an admitted executable inside its digest folder.
const EXECUTABLE_NAME: &str = "executable";
/// The mode of a folder that the store creates: only its owner may enter or write it.
const PRIVATE_FOLDER: Mode = Mode::RWXU;
/// The mode of an admitted executable: read and run by its owner, and written by no one.
const EXECUTABLE_MODE: Mode = Mode::RUSR.union(Mode::XUSR);
/// How many staging names are tried before a publication gives up.
const STAGING_ATTEMPTS: u32 = 64;

/// Whether a folder of the store belongs to this user and is writable by no one else.
const fn private_to_user(stat: &Stat, user: u32) -> bool {
    stat.st_uid == user && stat.st_mode & 0o022 == 0
}

/// Whether an ancestor of the store root may hold it. It is owned by this user or by root, and no
/// group can write it: a group can have several members, and a group that is this user's alone is not
/// something this check can establish on every host. Others may write it only when it is sticky.
const fn trusted_ancestor(stat: &Stat, user: u32) -> bool {
    let owner = stat.st_uid == user || stat.st_uid == 0;
    let sticky = stat.st_mode & 0o1000 != 0;
    let group_writable = stat.st_mode & 0o020 != 0;
    let other_writable = stat.st_mode & 0o002 != 0 && !sticky;
    owner && !group_writable && !other_writable
}

fn untrusted(path: &Path, reason: impl Into<String>) -> AdmissionError {
    AdmissionError::Untrusted { path: path.to_owned(), reason: reason.into() }
}

fn store_error(error: Errno) -> AdmissionError {
    AdmissionError::Store(io::Error::from(error).to_string())
}

/// Resolves the store root once. A relative or unnormalised path is refused; otherwise the longest
/// prefix that exists is canonicalised, as `canonical_prefix` describes.
fn resolve_root(root: &Path) -> Result<PathBuf, AdmissionError> {
    if !root.is_absolute() {
        return Err(untrusted(root, "the store root is not an absolute path"));
    }
    if root
        .components()
        .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return Err(untrusted(root, "the store root is not normalised"));
    }
    canonical_prefix(root)
}

/// Canonicalises the longest prefix of `root` that exists, so that a link in it is followed a single
/// time. The names that do not exist yet are kept, and are created beneath the resolved prefix by the
/// walk that follows.
fn canonical_prefix(root: &Path) -> Result<PathBuf, AdmissionError> {
    for existing in root.ancestors() {
        match existing.canonicalize() {
            Ok(resolved) => {
                let missing = root
                    .strip_prefix(existing)
                    .unwrap_or_else(|_| Path::new(""));
                return Ok(missing
                    .components()
                    .fold(resolved, |path, name| path.join(name)));
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(untrusted(root, error.to_string()));
            }
            Err(_) => {}
        }
    }
    Err(untrusted(root, "no part of the store root exists"))
}

/// Opens one folder beneath `parent` by its name, without following a link. A missing folder is
/// created when `create` is set, with the private mode. The folder must pass `check`.
fn folder_at(
    parent: &OwnedFd,
    name: &OsStr,
    create: bool,
    check: impl Fn(&Stat) -> bool,
    root: &Path,
) -> Result<OwnedFd, AdmissionError> {
    let describe = |error: Errno| {
        untrusted(
            root,
            format!("{}: {}", name.to_string_lossy(), io::Error::from(error)),
        )
    };
    let folder = open_folder(parent, name, create).map_err(describe)?;
    let stat = fstat(&folder).map_err(store_error)?;
    if check(&stat) {
        return Ok(folder);
    }
    Err(untrusted(
        root,
        format!(
            "{} is not trusted: owner {}, mode {:o}",
            name.to_string_lossy(),
            stat.st_uid,
            stat.st_mode & 0o7777
        ),
    ))
}

/// Opens one folder beneath `parent` without following a link, and creates it with the private mode
/// first when it is missing and `create` is set.
fn open_folder(parent: &OwnedFd, name: &OsStr, create: bool) -> Result<OwnedFd, Errno> {
    let flags = OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let open = || openat(parent, name, flags, Mode::empty());
    match open() {
        Err(Errno::NOENT) if create => match mkdirat(parent, name, PRIVATE_FOLDER) {
            Ok(()) | Err(Errno::EXIST) => open(),
            Err(error) => Err(error),
        },
        opened => opened,
    }
}

/// Opens the store root along its resolved path. Each ancestor is checked, and the root itself must be
/// private to this user, so that no one else can rename or replace it.
fn store_root(resolved: &Path, create: bool) -> Result<OwnedFd, AdmissionError> {
    let mut names = Vec::new();
    for component in resolved.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => names.push(name),
            _ => {
                return Err(untrusted(
                    resolved,
                    "the resolved store root is not normalised",
                ));
            }
        }
    }
    let Some((last, ancestors)) = names.split_last() else {
        return Err(untrusted(resolved, "the store root is the filesystem root"));
    };
    let user = geteuid().as_raw();
    let mut dir = open(
        "/",
        OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(store_error)?;
    for name in ancestors {
        dir = folder_at(
            &dir,
            name,
            create,
            |stat| trusted_ancestor(stat, user),
            resolved,
        )?;
    }
    folder_at(
        &dir,
        last,
        create,
        |stat| private_to_user(stat, user),
        resolved,
    )
}

/// Opens the digest folder beneath the resolved store root, creating the operator folder and the digest
/// folder when `create` is set.
fn digest_folder(store: &OwnedFd, root: &Path, digest: &str, create: bool) -> Result<OwnedFd, AdmissionError> {
    let user = geteuid().as_raw();
    let private = |stat: &Stat| private_to_user(stat, user);
    let operator = folder_at(store, OsStr::new(OPERATOR_FOLDER), create, private, root)?;
    folder_at(&operator, OsStr::new(digest), create, private, root)
}

/// Reads the rest of a regular file through its handle, bounded by the size limit.
fn read_bounded(file: File, path: &Path) -> Result<Vec<u8>, AdmissionError> {
    let mut bytes = Vec::new();
    file.take(SIZE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| AdmissionError::Unreadable { path: path.to_owned(), reason: error.to_string() })?;
    if u64::try_from(bytes.len()).map_or(true, |len| len > SIZE_LIMIT) {
        return Err(AdmissionError::TooLarge { path: path.to_owned(), limit: SIZE_LIMIT });
    }
    Ok(bytes)
}

fn source_error(source: &Path, error: Errno) -> AdmissionError {
    let reason = if error == Errno::LOOP {
        "it is a symbolic link; name the executable itself".to_owned()
    } else {
        io::Error::from(error).to_string()
    };
    AdmissionError::Unreadable { path: source.to_owned(), reason }
}

/// Reads the source once, through one handle opened without following a link and without blocking. A
/// pipe or a device is refused by its `fstat` before any byte is read, so a swapped pipe cannot hold
/// the admission.
fn read_source(source: &Path) -> Result<Vec<u8>, AdmissionError> {
    let handle = open(
        source,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|error| source_error(source, error))?;
    let stat = fstat(&handle).map_err(|error| source_error(source, error))?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return Err(AdmissionError::NotRegular(source.to_owned()));
    }
    read_bounded(File::from(handle), source)
}

/// Opens a placed copy for reading. Absence is told apart from a link or an error, and a link is
/// refused as a change of the copy.
fn entry_of(folder: &OwnedFd, path: &Path) -> Result<Option<OwnedFd>, AdmissionError> {
    match openat(
        folder,
        EXECUTABLE_NAME,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(entry) => Ok(Some(entry)),
        Err(Errno::NOENT) => Ok(None),
        Err(Errno::LOOP) => Err(AdmissionError::Changed(path.to_owned())),
        Err(error) => Err(AdmissionError::Unreadable { path: path.to_owned(), reason: io::Error::from(error).to_string() }),
    }
}

/// The digest of a placed copy, read through its handle. A copy is a change unless it is a regular file
/// of this user that neither its group nor others can write, so a file that others could alter is never
/// adopted, whatever its bytes.
fn digest_of(entry: OwnedFd, path: &Path, user: u32) -> Result<String, AdmissionError> {
    let stat = fstat(&entry).map_err(store_error)?;
    let regular = FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile;
    if !regular || stat.st_uid != user || stat.st_mode & 0o022 != 0 {
        return Err(AdmissionError::Changed(path.to_owned()));
    }
    let bytes = read_bounded(File::from(entry), path)?;
    Ok(hex(Hasher::digest(&bytes).as_slice()))
}

/// Accepts a placed copy only when it is private and its bytes have the digest. A copy with other bytes,
/// or one that others can write, is refused and is never replaced.
fn adopt(entry: OwnedFd, digest: &str, path: &Path) -> Result<(), AdmissionError> {
    let user = geteuid().as_raw();
    if digest_of(entry, path, user)? == digest {
        Ok(())
    } else {
        Err(AdmissionError::Changed(path.to_owned()))
    }
}

/// Writes the bytes into a new staging name in the digest folder, reads them back through a new handle
/// and checks the digest. A staging name that exists is skipped, never reused.
fn stage(folder: &OwnedFd, digest: &str, bytes: &[u8], path: &Path) -> Result<String, AdmissionError> {
    for attempt in 0..STAGING_ATTEMPTS {
        let name = format!(".stage-{}-{attempt}", std::process::id());
        let handle = match openat(
            folder,
            name.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            EXECUTABLE_MODE,
        ) {
            Ok(handle) => handle,
            Err(Errno::EXIST) => continue,
            Err(error) => return Err(store_error(error)),
        };
        let mut file = File::from(handle);
        let written = file.write_all(bytes).and_then(|()| file.sync_all());
        let checked = written
            .map_err(|error| AdmissionError::Store(error.to_string()))
            .and_then(|()| {
                let read = openat(
                    folder,
                    name.as_str(),
                    OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(store_error)?;
                if digest_of(read, path, geteuid().as_raw())? == digest {
                    Ok(())
                } else {
                    Err(AdmissionError::Store(
                        "the staged bytes did not verify".to_owned(),
                    ))
                }
            });
        if let Err(error) = checked {
            let _ = unlinkat(folder, name.as_str(), AtFlags::empty());
            return Err(error);
        }
        return Ok(name);
    }
    Err(AdmissionError::Store(
        "no free staging name in the store".to_owned(),
    ))
}

/// Places the verified bytes as the entry of the digest folder, without replacing anything. An existing
/// entry is checked and used, or refused. A concurrent publisher's entry is accepted only after its
/// bytes are checked here.
fn place(folder: &OwnedFd, digest: &str, bytes: &[u8], path: &Path) -> Result<(), AdmissionError> {
    if let Some(entry) = entry_of(folder, path)? {
        return adopt(entry, digest, path);
    }
    let staged = stage(folder, digest, bytes, path)?;
    let linked = linkat(
        folder,
        staged.as_str(),
        folder,
        EXECUTABLE_NAME,
        AtFlags::empty(),
    );
    unlinkat(folder, staged.as_str(), AtFlags::empty()).map_err(store_error)?;
    match linked {
        // `EEXIST`: another publisher placed the entry first. Its bytes are checked below.
        Ok(()) | Err(Errno::EXIST) => {}
        Err(error) => return Err(store_error(error)),
    }
    match entry_of(folder, path)? {
        Some(entry) => adopt(entry, digest, path),
        None => Err(AdmissionError::Changed(path.to_owned())),
    }
}

/// Admits the operator's executable into the store at `root`. Returns the resolved store root and the
/// resolved path of the placed copy: the only paths that are verified and launched.
pub(super) fn admit(root: &Path, request: &OperatorExecutable) -> Result<(PathBuf, PathBuf), AdmissionError> {
    let resolved = resolve_root(root)?;
    let store = store_root(&resolved, true)?;
    let bytes = read_source(&request.source)?;
    let actual = hex(Hasher::digest(&bytes).as_slice());
    if actual != request.sha256.as_str() {
        return Err(AdmissionError::Digest { expected: request.sha256.clone(), actual });
    }
    let folder = digest_folder(&store, &resolved, &actual, true)?;
    stale::clear_ended(&folder)?;
    let path = placed_path(&resolved, &actual);
    place(&folder, &actual, &bytes, &path)?;
    Ok((resolved, path))
}

/// Checks a placed copy again against its digest, through the resolved store root that admission
/// returned. The root is not resolved again: a link swapped in since then is not followed.
pub(super) fn verify(resolved: &Path, digest: &str) -> Result<(), AdmissionError> {
    let store = store_root(resolved, false)?;
    let folder = digest_folder(&store, resolved, digest, false)?;
    let path = placed_path(resolved, digest);
    match entry_of(&folder, &path)? {
        Some(entry) => adopt(entry, digest, &path),
        None => Err(AdmissionError::Changed(path)),
    }
}

fn placed_path(resolved: &Path, digest: &str) -> PathBuf {
    resolved
        .join(OPERATOR_FOLDER)
        .join(digest)
        .join(EXECUTABLE_NAME)
}
