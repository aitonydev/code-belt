//! The text of the files that an answer names, the examination of a text for a name, and the
//! digests of the files that an answer rests on.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::fd::OwnedFd;
use std::path::Path;

use code_contract::WorkspacePath;
use rayon::prelude::*;
use rustix::fs::{Mode, OFlags};

use crate::syntax;
use crate::syntax::formats::{Format, SqlDialect, declared_sql_dialect};

use super::gap::NOT_REGULAR;
use super::line::occurrences_of;
use super::scan::Candidate;

fn decode(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|error| format!("the file is not valid UTF-8: {error}"))
}

/// Reads one named file that the scan did not keep: the file of the target, or a file that the
/// provider named. Git ignores such a file. It is read only when it is inside the workspace.
pub(crate) fn read(root: &Path, file: &WorkspacePath, name: &str) -> Result<Candidate, String> {
    examine(text(root, file)?, file, name)
        .ok_or_else(|| "the file could not be parsed, so its occurrences have no syntax".to_owned())
}

/// The text of one named file of the workspace. It is read only when it is inside the workspace.
pub(crate) fn text(root: &Path, file: &WorkspacePath) -> Result<String, String> {
    let (mut handle, size) = open_input(root, file)?;
    let mut bytes = Vec::with_capacity(usize::try_from(size.min(1024 * 1024)).map_err(|error| error.to_string())?);
    std::io::copy(&mut handle, &mut bytes).map_err(|error| error.to_string())?;
    decode(bytes)
}

/// `WorkspacePath` excludes absolute paths and parent components. Follow
/// links only through canonical admission, then require the physical path
/// to remain link-free while it is opened.
pub(crate) fn open_input(root: &Path, file: &WorkspacePath) -> Result<(File, u64), String> {
    let path = root.join(file.as_str());
    if path.symlink_metadata().is_ok_and(|kind| kind.is_file())
        && let Ok(opened) = open_physical(&path)
    {
        return Ok(opened);
    }
    open_physical(&admitted_path(root, file)?)
}

pub(super) fn open_physical(path: &Path) -> Result<(File, u64), String> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY;
    let file = File::from(open_no_links(path, flags).map_err(|error| error.to_string())?);
    let meta = file.metadata().map_err(|error| error.to_string())?;
    if !meta.is_file() {
        return Err(NOT_REGULAR.to_owned());
    }
    Ok((file, meta.len()))
}

#[cfg(target_vendor = "apple")]
fn open_no_links(path: &Path, flags: OFlags) -> rustix::io::Result<OwnedFd> {
    rustix::fs::open(path, flags | OFlags::NOFOLLOW_ANY, Mode::empty())
}

#[cfg(not(target_vendor = "apple"))]
fn open_no_links(path: &Path, flags: OFlags) -> rustix::io::Result<OwnedFd> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{CWD, ResolveFlags, openat2};
        use rustix::io::Errno;

        match openat2(CWD, path, flags, Mode::empty(), ResolveFlags::NO_SYMLINKS) {
            Err(Errno::NOSYS | Errno::PERM) => {}
            result => return result,
        }
    }
    open_components(path, flags)
}

#[cfg(not(target_vendor = "apple"))]
pub(super) fn open_components(path: &Path, flags: OFlags) -> rustix::io::Result<OwnedFd> {
    use rustix::fs::{open, openat};
    use rustix::io::Errno;

    let mut parts = path.iter();
    let file = parts.next_back().ok_or(Errno::INVAL)?;
    let directory = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    #[cfg(target_os = "linux")]
    let directory = directory | OFlags::PATH;
    let mut parent = open(parts.next().ok_or(Errno::INVAL)?, directory, Mode::empty())?;
    for part in parts {
        parent = openat(&parent, part, directory, Mode::empty())?;
    }
    openat(parent, file, flags | OFlags::NOFOLLOW, Mode::empty())
}

pub(crate) fn admitted_path(root: &Path, file: &WorkspacePath) -> Result<std::path::PathBuf, String> {
    let path = fs::canonicalize(root.join(file.as_str())).map_err(|error| error.to_string())?;
    if !path.starts_with(root) {
        return Err("the symbolic link leads outside the workspace".to_owned());
    }
    if !path.is_file() {
        return Err("the path does not name a regular file".to_owned());
    }
    Ok(path)
}

/// Proves absence through workspace-owned folders. A symbolic link or an unreadable parent
/// cannot establish absence, including a dangling final link.
pub(crate) fn missing_file(root: &Path, file: &WorkspacePath) -> Result<bool, rustix::io::Errno> {
    use rustix::fs::{AtFlags, open, openat, statat};
    use rustix::io::Errno;

    let flags = OFlags::DIRECTORY | OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut folder = open(root, flags, Mode::empty())?;
    let mut parts = file.as_str().split('/').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return match statat(&folder, part, AtFlags::SYMLINK_NOFOLLOW) {
                Err(Errno::NOENT) => Ok(true),
                Err(error) => Err(error),
                Ok(_) => Ok(false),
            };
        }
        folder = match openat(&folder, part, flags, Mode::empty()) {
            Ok(folder) => folder,
            Err(Errno::NOENT) => return Ok(true),
            Err(error) => return Err(error),
        };
    }
    Ok(false)
}

/// Every occurrence of the name in a text, each marked as code or not, and its module bindings.
pub(crate) fn examine(text: String, file: &WorkspacePath, name: &str) -> Option<Candidate> {
    let (occurrences, syntax) = occurrences_with(&text, file, name, |text| {
        syntax::name_in_file(text, file, name)
    })?;
    Some(Candidate {
        digest: blake3::hash(text.as_bytes()),
        text: text.into(),
        occurrences,
        bindings: syntax.bindings,
        calls: BTreeMap::new(),
        imports: syntax.imports,
    })
}

/// Read another spelling against the syntax without copying or hashing the source again.
pub(super) fn occurrences_with(
    text: &str,
    file: &WorkspacePath,
    name: &str,
    read: impl FnOnce(&str) -> Option<syntax::NameInFile>,
) -> Option<(Vec<super::occurrence::Occurrence>, syntax::NameInFile)> {
    let occurrences = occurrences_of(text, name);
    let syntax = if occurrences.is_empty() && !may_export_all(text) && !may_escape(Path::new(file.as_str()), text) {
        syntax::NameInFile::default()
    } else {
        read(text)?
    };
    classify(text, occurrences, syntax)
}

pub(super) fn classify(
    text: &str,
    mut occurrences: Vec<super::Occurrence>,
    syntax: syntax::NameInFile,
) -> Option<(Vec<super::Occurrence>, syntax::NameInFile)> {
    if !syntax.escaped.is_empty() {
        let escaped = syntax
            .escaped
            .iter()
            .map(|range| super::occurrence_at(text, range.start, range.end));
        occurrences.extend(escaped.collect::<Result<Vec<_>, _>>().ok()?);
        occurrences.sort_by_key(|at| at.start_byte);
    }
    for occurrence in &mut occurrences {
        occurrence.is_code = syntax.code.contains(&occurrence.start_byte);
        occurrence.declares = syntax.declares.contains(&occurrence.start_byte);
    }
    Some((occurrences, syntax))
}

/// Identifier escapes and quoted import names both require Oxc's decoded spelling.
pub(super) fn may_escape(path: &Path, text: &str) -> bool {
    crate::provider::Language::of(path) == Some(crate::provider::Language::TypeScript)
        && (text.contains("\\u") || text.contains("\\x"))
}

/// A file may re-export a name even when it does not spell that name: through `export *`,
/// written with any white space between the keyword and the star.
pub(crate) fn may_export_all(text: &str) -> bool {
    text.match_indices("export")
        .any(|(at, keyword)| text[at + keyword.len()..].trim_start().starts_with('*'))
}

/// The number of files from which a snapshot is taken on several threads.
pub(super) const PARALLEL_FROM: usize = 16;

/// The digest of each file as it is now. A file that cannot be read has no digest, so it
/// differs from every earlier state of it.
pub(crate) fn snapshot(root: &Path, files: &[&WorkspacePath]) -> BTreeMap<WorkspacePath, blake3::Hash> {
    let digest = |file: &&WorkspacePath| {
        let (input, size) = open_input(root, file).ok()?;
        let (hash, _) = super::digests::digest(&input, size)?;
        Some(((*file).clone(), hash))
    };
    // Small sets cost less to hash serially than to start a thread pool.
    if files.len() < PARALLEL_FROM {
        files.iter().filter_map(digest).collect()
    } else {
        files
            .par_iter()
            .with_min_len(PARALLEL_FROM)
            .filter_map(digest)
            .collect()
    }
}

/// One name for the state of every file that an answer rests on.
pub(crate) fn snapshot_name(snapshot: &BTreeMap<WorkspacePath, blake3::Hash>) -> String {
    let mut hasher = blake3::Hasher::new();
    for (file, digest) in snapshot {
        hasher.update(file.as_str().as_bytes());
        hasher.update(&[0]);
        hasher.update(digest.as_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

/// The SQL dialect the project of `file` declares, when the file is SQL.
pub(crate) fn sql_dialect(root: &Path, file: &WorkspacePath, format: Format) -> Option<SqlDialect> {
    format
        .is_sql()
        .then(|| project_sql_dialect(root, file))
        .flatten()
}

/// The SQL dialect the project of `file` declares, for the SQL that a file of any language holds.
pub(crate) fn project_sql_dialect(root: &Path, file: &WorkspacePath) -> Option<SqlDialect> {
    declared_sql_dialect(file, &|config| text(root, config).ok())
}
