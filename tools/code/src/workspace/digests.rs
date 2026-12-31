//! The digests of the files that this process hashed, each known by the state of its file: a file
//! whose device, inode, size and times of change are the same holds the same bytes. The time of
//! the inode's own change is part of it, which a program cannot set back as it can the time of
//! its content. So a question hashes only what changed since the last one.

use std::fs::{File, Metadata};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::sync::LazyLock;

use quick_cache::sync::Cache;

/// The files of a few large workspaces; one takes about a hundred bytes.
const KEPT_FILES: usize = 65_536;

/// A file system may give two writes close together one time. A digest is kept only when the file
/// was last changed longer ago than this, so the next write gives another time.
const SETTLED_SECONDS: i64 = 2;

static DIGESTS: LazyLock<Cache<FileState, blake3::Hash>> = LazyLock::new(|| Cache::new(KEPT_FILES));

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct FileState {
    device: u64,
    inode: u64,
    size: u64,
    content_changed: (i64, i64),
    inode_changed: (i64, i64),
}

impl FileState {
    /// The state of what the path leads to. `None`: nothing is there.
    pub(crate) fn at(path: &std::path::Path) -> Option<Self> {
        Some(Self::of(&std::fs::metadata(path).ok()?))
    }

    pub(crate) fn of(meta: &Metadata) -> Self {
        Self {
            device: meta.dev(),
            inode: meta.ino(),
            size: meta.size(),
            content_changed: (meta.mtime(), meta.mtime_nsec()),
            inode_changed: (meta.ctime(), meta.ctime_nsec()),
        }
    }

    pub(crate) fn digest_into(&self, hasher: &mut blake3::Hasher) {
        for number in [self.device, self.inode, self.size] {
            hasher.update(&number.to_le_bytes());
        }
        for number in [
            self.content_changed.0,
            self.content_changed.1,
            self.inode_changed.0,
            self.inode_changed.1,
        ] {
            hasher.update(&number.to_le_bytes());
        }
    }

    /// Whether every later write gives the file another time. `now` is in seconds since 1970.
    pub(crate) fn is_settled(&self, now: i64) -> bool {
        self.content_changed.0.max(self.inode_changed.0) + SETTLED_SECONDS < now
    }
}

/// The digest of an open file of at most `limit` bytes, with the number of its bytes. `None`: it
/// cannot be read or it is longer.
pub(super) fn digest(file: &File, limit: u64) -> Option<(blake3::Hash, u64)> {
    digest_at(file, limit, || {
        ait_process::clock::wall_clock().map(|(now, _)| now.unix_seconds())
    })
}

/// The digest of the file that a path leads to. `None`: it is not a file, or it cannot be read.
pub(crate) fn digest_of(path: &std::path::Path) -> Option<blake3::Hash> {
    // A pipe would hold an open until somebody writes to it.
    let regular = std::fs::metadata(path).ok()?.is_file();
    let file = regular.then(|| File::open(path))?.ok()?;
    digest(&file, u64::MAX - 1).map(|(hash, _)| hash)
}

/// `digest`, with the clock that says whether the file is settled.
pub(super) fn digest_at(file: &File, limit: u64, now: impl FnOnce() -> Option<i64>) -> Option<(blake3::Hash, u64)> {
    let before = FileState::of(&file.metadata().ok()?);
    if before.size > limit {
        return None;
    }
    if let Some(known) = DIGESTS.get(&before) {
        return Some((known, before.size));
    }
    let mut hash = blake3::Hasher::new();
    let bytes = std::io::copy(&mut file.take(limit + 1), &mut hash).ok()?;
    let hash = hash.finalize();
    let unchanged = bytes == before.size && FileState::of(&file.metadata().ok()?) == before;
    if unchanged && now().is_some_and(|now| before.is_settled(now)) {
        DIGESTS.insert(before, hash);
    }
    (bytes <= limit).then_some((hash, bytes))
}

#[test]
fn a_file_changed_a_moment_ago_is_not_settled() {
    let changed = |content: i64, inode: i64| FileState {
        device: 1,
        inode: 2,
        size: 3,
        content_changed: (content, 0),
        inode_changed: (inode, 0),
    };
    assert!(changed(100, 100).is_settled(103));
    assert!(!changed(100, 100).is_settled(102));
    assert!(!changed(90, 102).is_settled(103));
    assert!(!changed(200, 100).is_settled(103));
}
