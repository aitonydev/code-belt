//! A bounded live snapshot of workspace inputs, including the inventory of paths.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use code_contract::WorkspacePath;
use rayon::prelude::*;

use crate::{syntax, workspace};

pub(crate) type Digests = BTreeMap<WorkspacePath, blake3::Hash>;

// A cache miss must not compete with a live reference query for unbounded I/O.
const MAX_FILES: usize = 20_000;
const MAX_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) fn capture(root: &Path, stop: &dyn Fn() -> bool) -> Option<Digests> {
    from_entries(root, &workspace::entries(root), stop)
}

pub(super) fn from_entries(root: &Path, entries: &[super::walk::Entry], stop: &dyn Fn() -> bool) -> Option<Digests> {
    let entries = entries
        .iter()
        .map(Result::as_ref)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let inputs: Vec<_> = entries
        .into_iter()
        .filter(|entry| is_input_entry(entry))
        .collect();
    if stop() || inputs.len() > MAX_FILES {
        return None;
    }
    let remaining = AtomicU64::new(MAX_BYTES);
    let captured: Option<Digests> = inputs
        .par_iter()
        .map(|entry| {
            let path = WorkspacePath::parse(entry.path().strip_prefix(root).ok()?.to_str()?).ok()?;
            let digest = entry_digest(root, entry, &path, &remaining)?;
            Some((path, digest))
        })
        .collect();
    captured.filter(|_| !stop())
}

fn entry_digest(root: &Path, entry: &ignore::DirEntry, path: &WorkspacePath, remaining: &AtomicU64) -> Option<blake3::Hash> {
    if entry.path_is_symlink() {
        return link_digest(root, entry.path(), remaining);
    }
    digest(super::text::open_input(root, path).ok()?, remaining)
}

fn link_digest(root: &Path, link: &Path, remaining: &AtomicU64) -> Option<blake3::Hash> {
    let written = fs::read_link(link).ok()?;
    let real = fs::canonicalize(link).ok()?;
    let destination = real.strip_prefix(root).ok()?;
    let mut hash = blake3::Hasher::new();
    hash.update(b"link\0");
    hash.update(written.as_os_str().as_encoded_bytes());
    hash.update(b"\0");
    hash.update(destination.as_os_str().as_encoded_bytes());
    if (is_input(link) || is_input(&real)) && fs::metadata(&real).ok()?.is_file() {
        hash.update(b"\0");
        hash.update(digest(super::text::open_physical(&real).ok()?, remaining)?.as_bytes());
    }
    (fs::read_link(link).ok()? == written && fs::canonicalize(link).ok()? == real).then(|| hash.finalize())
}

/// The files that a capture would read, with no limit on their number or their size.
pub(crate) fn inputs(root: &Path) -> Vec<WorkspacePath> {
    workspace::entries(root)
        .iter()
        .flatten()
        .filter(|entry| is_input_entry(entry))
        .filter_map(|entry| WorkspacePath::parse(entry.path().strip_prefix(root).ok()?.to_str()?).ok())
        .collect()
}

fn is_input_entry(entry: &ignore::DirEntry) -> bool {
    entry
        .file_type()
        .is_none_or(|kind| !kind.is_dir() && (kind.is_symlink() || is_input(entry.path())))
}

fn is_input(path: &Path) -> bool {
    syntax::language::of(path).is_some()
        || workspace::unread_language(path).is_some()
        || path.ends_with(".cargo/config")
        || path.ends_with("rust-toolchain")
        || matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("jsonc" | "toml" | "lock" | "lockb")
        )
}

fn digest((file, _): (File, u64), remaining: &AtomicU64) -> Option<blake3::Hash> {
    let (hash, bytes) = super::digests::digest(&file, remaining.load(Ordering::Relaxed))?;
    remaining
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
            left.checked_sub(bytes)
        })
        .ok()?;
    Some(hash)
}
