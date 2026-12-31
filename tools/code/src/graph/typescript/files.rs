//! The resolver can read only below the admitted workspace.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use code_contract::{Gap, WorkspacePath};
use oxc_resolver::{FileMetadata, FileSystem, ResolveError};

use super::Graph;

#[derive(Default)]
struct Reads {
    versions: BTreeMap<WorkspacePath, blake3::Hash>,
    gaps: BTreeMap<WorkspacePath, String>,
}

#[derive(Clone, Default)]
pub(super) struct AdmittedFiles {
    root: PathBuf,
    reads: Arc<Mutex<Reads>>,
    previous: Option<PreviousTree>,
}

pub(in crate::graph) type BeforeFiles = BTreeMap<WorkspacePath, Option<Vec<u8>>>;

#[derive(Clone)]
struct PreviousTree {
    files: Arc<BeforeFiles>,
    directories: Arc<BTreeSet<PathBuf>>,
}

enum Historical<'a> {
    File(&'a [u8]),
    Directory,
    Missing,
    Live,
}

impl Historical<'_> {
    fn metadata(&self) -> Option<io::Result<FileMetadata>> {
        match self {
            Self::File(_) => Some(Ok(FileMetadata::new(true, false, false))),
            Self::Directory => Some(Ok(FileMetadata::new(false, true, false))),
            Self::Missing => Some(Err(io::ErrorKind::NotFound.into())),
            Self::Live => None,
        }
    }
}

impl AdmittedFiles {
    pub(super) fn at(root: &Path) -> Self {
        Self { root: root.to_path_buf(), ..Self::default() }
    }

    pub(super) fn before(root: &Path, files: Arc<BeforeFiles>) -> Self {
        let directories = files
            .iter()
            .filter(|(_, value)| value.is_some())
            .flat_map(|(file, _)| Path::new(file.as_str()).ancestors().skip(1))
            .map(Path::to_path_buf)
            .collect();
        Self { previous: Some(PreviousTree { files, directories: Arc::new(directories) }), ..Self::at(root) }
    }

    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    fn logical_path<'p>(&self, path: &'p Path) -> Option<&'p Path> {
        let relative = path.strip_prefix(&self.root).ok()?;
        relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
            .then_some(relative)
    }

    fn admit(&self, path: &Path) -> io::Result<PathBuf> {
        if !self.root.is_absolute() || self.logical_path(path).is_none() {
            return Err(io::ErrorKind::NotFound.into());
        }
        if let Some(metadata) = self.historical(path).metadata() {
            return metadata.map(|_| path.to_path_buf());
        }
        let canonical = fs::canonicalize(path)?;
        if !canonical.starts_with(&self.root) {
            let error = io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the path leads outside the workspace",
            );
            // A package store that links outside the workspace holds no module of it, so the
            // resolver's search through it is no gap. A store inside the workspace is read as usual.
            if !self.logical_path(path).is_some_and(Self::package_store) {
                self.gap(path, &error);
            }
            return Err(error);
        }
        if matches!(self.historical(&canonical), Historical::Missing) {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(canonical)
    }

    fn historical(&self, path: &Path) -> Historical<'_> {
        let Some(tree) = &self.previous else {
            return Historical::Live;
        };
        let Some(relative) = self.logical_path(path) else {
            return Historical::Missing;
        };
        let selected = self
            .workspace_file(path)
            .and_then(|file| tree.files.get(&file))
            .map(|contents| {
                contents
                    .as_deref()
                    .map_or(Historical::Missing, Historical::File)
            });
        tree.directories
            .contains(relative)
            .then_some(Historical::Directory)
            .or(selected)
            .or_else(|| {
                path.ancestors()
                    .skip(1)
                    .filter_map(|parent| self.workspace_file(parent))
                    .any(|parent| tree.files.get(&parent).is_some_and(Option::is_some))
                    .then_some(Historical::Missing)
            })
            .unwrap_or(Historical::Live)
    }

    /// A package is not a workspace module, so a path in the package store is never admitted: a
    /// link from the store to a folder outside the workspace is then no gap.
    pub(super) fn module_path(&self, path: &Path) -> Result<Option<WorkspacePath>, ()> {
        if self.logical_path(path).is_some_and(Self::package_store) {
            return Ok(None);
        }
        let canonical = self.admit(path).map_err(|_| ())?;
        let relative = self.logical_path(&canonical).ok_or(())?;
        if Self::package_store(relative) {
            return Ok(None);
        }
        WorkspacePath::parse(relative.to_str().ok_or(())?)
            .map(Some)
            .map_err(|_| ())
    }

    /// Whether a workspace-relative path lies in the package store, `node_modules`.
    fn package_store(relative: &Path) -> bool {
        relative
            .components()
            .any(|part| part.as_os_str() == "node_modules")
    }

    /// The versions and gaps that the scan read. A scan whose state a reader poisoned keeps none of
    /// it, and names the interruption instead.
    pub(super) fn finish(self, graph: &mut Graph) {
        let Ok(mut reads) = self.reads.lock() else {
            graph
                .gaps
                .push(Gap::ScanInterrupted { reason: "a reader panicked while it held the scan state".to_owned() });
            return;
        };
        graph.read.append(&mut reads.versions);
        graph.gaps.extend(
            std::mem::take(&mut reads.gaps)
                .into_iter()
                .map(|(file, reason)| Gap::UnreadableFile { file, reason }),
        );
    }

    /// Runs `update` on the scan state, unless a reader panicked while it held the state. A
    /// poisoned state is never used; `finish` names it as an interrupted scan.
    fn update(&self, update: impl FnOnce(&mut Reads)) {
        if let Ok(mut reads) = self.reads.lock() {
            update(&mut reads);
        }
    }

    fn workspace_file(&self, path: &Path) -> Option<WorkspacePath> {
        WorkspacePath::parse(self.logical_path(path)?.to_str()?).ok()
    }

    fn gap(&self, path: &Path, error: &io::Error) {
        if error.kind() != io::ErrorKind::NotFound
            && let Some(file) = self.workspace_file(path)
        {
            self.update(|reads| {
                reads.gaps.insert(file, error.to_string());
            });
        }
    }

    fn record(&self, path: &Path, result: &io::Result<Vec<u8>>) {
        match result {
            Ok(bytes) => {
                if let Some(file) = self.workspace_file(path) {
                    self.update(|reads| {
                        reads
                            .versions
                            .entry(file)
                            .or_insert_with(|| blake3::hash(bytes));
                    });
                }
            }
            Err(error) => self.gap(path, error),
        }
    }
}

impl FileSystem for AdmittedFiles {
    fn new() -> Self {
        Self::default()
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        let read = self
            .admit(path)
            .and_then(|path| match self.historical(&path) {
                Historical::File(bytes) => Ok(bytes.to_vec()),
                Historical::Directory | Historical::Missing => Err(io::ErrorKind::NotFound.into()),
                Historical::Live => {
                    if !fs::metadata(&path)?.is_file() {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "the resolver input is not a regular file",
                        ));
                    }
                    fs::read(path)
                }
            });
        self.record(path, &read);
        read
    }

    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        let bytes = self.read(path)?;
        String::from_utf8(bytes)
            .map_err(io::Error::other)
            .inspect_err(|error| self.gap(path, error))
    }

    fn metadata(&self, path: &Path) -> io::Result<FileMetadata> {
        let path = self.admit(path)?;
        self.historical(&path)
            .metadata()
            .unwrap_or_else(|| fs::metadata(path).map(FileMetadata::from))
    }

    fn symlink_metadata(&self, path: &Path) -> io::Result<FileMetadata> {
        self.historical(path).metadata().unwrap_or_else(|| {
            self.admit(path)?;
            fs::symlink_metadata(path).map(FileMetadata::from)
        })
    }

    fn read_link(&self, path: &Path) -> Result<PathBuf, ResolveError> {
        self.admit(path)?;
        if !matches!(self.historical(path), Historical::Live) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        Ok(fs::read_link(path)?)
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        self.admit(path)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use code_contract::Gap;

    use super::{AdmittedFiles, Graph};

    /// A reader that panics while it holds the scan state poisons it. A version read before the
    /// panic is then not used: the scan names the interruption as its only gap.
    #[test]
    fn a_poisoned_scan_state_keeps_nothing_and_names_the_interruption() {
        let files = AdmittedFiles::at(Path::new("/workspace"));
        files.record(
            Path::new("/workspace/a.ts"),
            &Ok(b"export const a = 1;\n".to_vec()),
        );
        let shared = Arc::clone(&files.reads);
        let panicked = std::thread::spawn(move || {
            let _held = shared.lock().expect("the state is not yet poisoned");
            panic!("a reader failed while it held the scan state");
        })
        .join();
        assert!(panicked.is_err(), "the reader panicked");
        let mut graph = Graph::default();
        files.finish(&mut graph);
        assert!(graph.read.is_empty(), "{:?}", graph.read);
        assert!(
            matches!(graph.gaps.as_slice(), [Gap::ScanInterrupted { .. }]),
            "{:?}",
            graph.gaps
        );
    }
}
