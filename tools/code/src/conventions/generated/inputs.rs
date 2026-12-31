//! Independent capture of the admitted package inputs of the Convex projection.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use code_contract::{GeneratedEvidenceReason, WorkspacePath};
use rustix::fs::{Mode, OFlags};

use super::{ConvexConfiguration, MODULE_MAP_OUTPUT};
use crate::workspace::Digests;

const MAX_FILES: usize = 4096;
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const OTHER_INPUTS: [&str; 3] = ["package.json", "convex.json", "bun.lock"];

#[derive(PartialEq, Eq)]
pub(super) struct Inputs {
    pub(super) modules: Vec<WorkspacePath>,
    pub(super) output: String,
    pub(super) source: blake3::Hash,
    pub(super) read: Digests,
}

pub(super) fn package(root: &Path, prefix: &Path) -> Result<PathBuf, GeneratedEvidenceReason> {
    let package = if prefix.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(prefix)
    };
    if fs::canonicalize(&package).ok().as_ref() != Some(&package) || !package.is_dir() {
        return Err(GeneratedEvidenceReason::ObservationMismatch);
    }
    Ok(package)
}

pub(super) fn capture(package: &Path, prefix: &Path, stop: &dyn Fn() -> bool) -> Result<Inputs, GeneratedEvidenceReason> {
    let modules = modules(package, stop).ok_or(GeneratedEvidenceReason::ObservationMissing)?;
    let mut source = blake3::Hasher::new();
    let mut digests = Digests::new();
    let mut remaining = MAX_BYTES;
    for name in OTHER_INPUTS
        .into_iter()
        .chain(modules.iter().map(WorkspacePath::as_str))
    {
        if stop() {
            return Err(GeneratedEvidenceReason::ObservationMissing);
        }
        let bytes = read(&package.join(name), &mut remaining).ok_or(GeneratedEvidenceReason::ObservationMissing)?;
        let admitted = match name {
            "package.json" => super::super::packages::declares(&bytes, "convex"),
            "convex.json" => serde_json::from_slice::<ConvexConfiguration>(&bytes).is_ok_and(|config| config.admitted()),
            _ => true,
        };
        admitted
            .then_some(())
            .ok_or(GeneratedEvidenceReason::ObservationMismatch)?;
        let length = u64::try_from(name.len()).map_err(|_| GeneratedEvidenceReason::ObservationMismatch)?;
        source.update(&length.to_le_bytes());
        source.update(name.as_bytes());
        let digest = blake3::hash(&bytes);
        source.update(digest.as_bytes());
        let file = prefix
            .join(name)
            .to_str()
            .and_then(|path| WorkspacePath::parse(path).ok())
            .ok_or(GeneratedEvidenceReason::ObservationMismatch)?;
        digests.insert(file, digest);
    }
    let output = utf8(&package.join(MODULE_MAP_OUTPUT), &mut remaining)?;
    Ok(Inputs { modules, output, source: source.finalize(), read: digests })
}

pub(super) fn output(root: &Path, output: &WorkspacePath) -> Result<String, GeneratedEvidenceReason> {
    let mut remaining = MAX_BYTES;
    utf8(&root.join(output.as_str()), &mut remaining)
}

pub(super) fn digest(root: &Path, file: &WorkspacePath) -> Option<blake3::Hash> {
    let mut remaining = MAX_BYTES;
    read(&root.join(file.as_str()), &mut remaining).map(|bytes| blake3::hash(&bytes))
}

fn utf8(path: &Path, remaining: &mut u64) -> Result<String, GeneratedEvidenceReason> {
    read(path, remaining)
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or(GeneratedEvidenceReason::OutputUnavailable)
}

fn modules(package: &Path, stop: &dyn Fn() -> bool) -> Option<Vec<WorkspacePath>> {
    let convex = package.join("convex");
    (fs::canonicalize(&convex).ok()? == convex).then_some(())?;
    let walk = ignore::WalkBuilder::new(&convex)
        .standard_filters(false)
        .follow_links(false)
        .filter_entry(|entry| {
            !(entry.file_type().is_some_and(|kind| kind.is_dir())
                && matches!(
                    entry.file_name().to_str(),
                    Some("_generated" | "test_support")
                ))
        })
        .build();
    let mut modules = Vec::new();
    for (seen, entry) in walk.enumerate() {
        (!stop() && seen != MAX_FILES).then_some(())?;
        let entry = entry.ok()?;
        let kind = entry.file_type()?;
        match (kind.is_file(), kind.is_dir()) {
            (true, _) if module_file(entry.file_name().to_str()?) => {
                let name = entry.path().strip_prefix(package).ok()?.to_str()?;
                modules.push(WorkspacePath::parse(name).ok()?);
            }
            (false, false) => return None,
            _ => {}
        }
    }
    modules.sort_unstable();
    Some(modules)
}

fn module_file(name: &str) -> bool {
    Path::new(name).extension().is_some_and(|ext| ext == "ts")
        && !name.ends_with(".d.ts")
        && !name.contains(".test.")
        && !matches!(name, "convex.config.ts" | "schema.ts" | "auth.config.ts")
}

fn read(path: &Path, remaining: &mut u64) -> Option<Vec<u8>> {
    if fs::canonicalize(path).ok()? != path {
        return None;
    }
    let file = regular(path).ok()?;
    let mut bytes = Vec::new();
    file.take(*remaining + 1).read_to_end(&mut bytes).ok()?;
    *remaining = remaining.checked_sub(u64::try_from(bytes.len()).ok()?)?;
    Some(bytes)
}

pub(super) fn regular(path: &Path) -> io::Result<File> {
    let fd = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let file = File::from(fd);
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(io::Error::other("the admitted path is not a regular file"))
    }
}

#[cfg(test)]
#[path = "../../../tests/process/internal/generated_inputs.rs"]
mod process;
