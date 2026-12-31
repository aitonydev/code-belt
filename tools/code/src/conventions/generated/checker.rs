//! Operator admission and bounded invocation of the pinned Convex checker.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ait_core::program::{Platform, pins};
use ait_process::program::{ProgramError, Store};
use ait_process::{Bounds, End, NativeRunner, Runner};
use code_contract::GeneratedEvidenceReason;
use sha2::{Digest, Sha256};

use super::receipt;

pub(super) const REVISION: &str = "a82544624ccc8f24ee96270c283950957260533b";
pub(super) const BUN_SHA256: &str = "d8996222cdc3dc7c6383221388394dcbdb4653c4d14d631ca32b0894e1e7c927";
const BUN_RELEASE: &str = "1.4.3-canary.20261017.1";
const CLOSURE: [(&str, &str); 3] = [
    (
        "scripts/convex-module-map.ts",
        "8e110977451763c2cf8d832b953827f0ee9ee84a085b71e8dc0884f3acbfd7e9",
    ),
    (
        "scripts/lib/repo-paths.ts",
        "bac8279927ddb77d3c7dea4e37afb3d1cb47825af5d4b98b76a81bae53206ad9",
    ),
    (
        "bunfig.toml",
        "ce68e53751aafdb4a8fd975554b9c5922d26f025fc8b636b19d7a77b24d9f2fa",
    ),
];

pub(super) struct Checker {
    directory: PathBuf,
    bun: PathBuf,
}

impl Checker {
    pub(super) fn resolve(workspace: &Path) -> Result<Self, GeneratedEvidenceReason> {
        let directory = config_directory().ok_or(GeneratedEvidenceReason::ObservationMissing)?;
        let directory = directory.join("code-belt/convex-module-map");
        if fs::canonicalize(&directory).map_err(|error| file_gap(&error))? != directory
            || directory.starts_with(workspace)
            || !directory.is_dir()
        {
            return Err(GeneratedEvidenceReason::ObservationMismatch);
        }
        verify_closure(&directory)?;
        Ok(Self { directory, bun: bun(workspace)? })
    }

    pub(super) fn verify_closure(&self) -> Result<(), GeneratedEvidenceReason> {
        verify_closure(&self.directory)
    }

    pub(super) fn run(&self, package: &Path, stop: &dyn Fn() -> bool) -> Result<(i32, Vec<u8>), GeneratedEvidenceReason> {
        let request = receipt::request(
            &self.bun,
            &self.directory.join("scripts/convex-module-map.ts"),
            &self.directory.join("bunfig.toml"),
            package,
        );
        let bounds = Bounds {
            deadline: Bounds::deadline_after(Duration::from_secs(12)),
            grace: Duration::from_millis(200),
            settlement: Duration::from_secs(2),
            poll_interval: Duration::from_millis(20),
            stdout_limit: 1024 * 1024,
            stderr_limit: 64 * 1024,
            stderr_tail: 4096,
        };
        let report = NativeRunner.run(request, bounds, stop);
        match report.end {
            End::Finished(status) => status
                .code()
                .map(|code| (code, report.stdout))
                .ok_or(GeneratedEvidenceReason::ObservationMissing),
            _ => Err(GeneratedEvidenceReason::ObservationMissing),
        }
    }
}

fn verify_closure(directory: &Path) -> Result<(), GeneratedEvidenceReason> {
    for (path, expected) in CLOSURE {
        verify_file(&directory.join(path), expected)?;
    }
    Ok(())
}

pub(super) fn bind_closure(inputs: blake3::Hash) -> blake3::Hash {
    let mut snapshot = blake3::Hasher::new_derive_key("code convex module map inputs v1");
    snapshot.update(inputs.as_bytes());
    for (_, digest) in CLOSURE {
        snapshot.update(digest.as_bytes());
    }
    snapshot.finalize()
}

fn config_directory() -> Option<PathBuf> {
    let absolute = |path: OsString| Some(PathBuf::from(path)).filter(|path| path.is_absolute());
    std::env::var_os("XDG_CONFIG_HOME")
        .and_then(absolute)
        .or_else(|| {
            std::env::var_os("HOME")
                .and_then(absolute)
                .map(|home| home.join(".config"))
        })
}

fn bun(workspace: &Path) -> Result<PathBuf, GeneratedEvidenceReason> {
    let platform = Platform::current()
        .filter(|platform| *platform == Platform::LinuxX64)
        .ok_or(GeneratedEvidenceReason::ObservationMissing)?;
    let pin = pins()
        .iter()
        .find(|pin| pin.name().as_str() == "bun-quality" && pin.version() == BUN_RELEASE)
        .ok_or(GeneratedEvidenceReason::ObservationMissing)?;
    let store = Store::default_location().ok_or(GeneratedEvidenceReason::ObservationMissing)?;
    let path = store
        .verified_path(pin, platform)
        .map_err(|error| program_gap(&error))?;
    if path.starts_with(workspace) {
        return Err(GeneratedEvidenceReason::ObservationMismatch);
    }
    verify_file(&path, BUN_SHA256)?;
    Ok(path)
}

fn verify_file(path: &Path, expected: &str) -> Result<(), GeneratedEvidenceReason> {
    const MAX_BYTES: u64 = 512 * 1024 * 1024;
    if fs::canonicalize(path).map_err(|error| file_gap(&error))? != path {
        return Err(GeneratedEvidenceReason::ObservationMismatch);
    }
    let file = super::inputs::regular(path).map_err(|error| file_gap(&error))?;
    let mut file = file.take(MAX_BYTES + 1);
    let mut digest = Sha256::new();
    let mut count = 0;
    let mut buffer = vec![0_u8; 64 * 1024];
    while let read @ 1.. = file.read(&mut buffer).map_err(|error| file_gap(&error))? {
        count += u64::try_from(read).map_err(|_| GeneratedEvidenceReason::ObservationMismatch)?;
        let bytes = buffer
            .get(..read)
            .ok_or(GeneratedEvidenceReason::ObservationMismatch)?;
        digest.update(bytes);
    }
    let actual = digest
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        });
    if count <= MAX_BYTES && actual == expected {
        Ok(())
    } else {
        Err(GeneratedEvidenceReason::ObservationMismatch)
    }
}

fn file_gap(error: &io::Error) -> GeneratedEvidenceReason {
    if error.kind() == io::ErrorKind::NotFound {
        GeneratedEvidenceReason::ObservationMissing
    } else {
        GeneratedEvidenceReason::ObservationMismatch
    }
}

const fn program_gap(error: &ProgramError) -> GeneratedEvidenceReason {
    match error {
        ProgramError::Absent => GeneratedEvidenceReason::ObservationMissing,
        _ => GeneratedEvidenceReason::ObservationMismatch,
    }
}

#[cfg(test)]
#[path = "../../../tests/process/internal/generated_checker.rs"]
mod process;
