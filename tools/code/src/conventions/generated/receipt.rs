//! The admitted Convex checker invocation and its private v1 receipt.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

use ait_process::{Input, Request};
use code_contract::{GeneratedEvidenceReason, WorkspacePath};
use serde::Deserialize;

use super::{MODULE_MAP_OUTPUT, ModuleMapObservation, ModuleMapSubject};

const SCHEMA: &str = "convex-api-module-map/1";
const IMPORT: &str = "import type * as ";
const MAP_START: &str = "declare const fullApi: ApiFromModules<{";
const MAP_END: &str = "}>;";

/// Checks routing before the owner admits the corresponding directory under the workspace.
pub(super) fn package_prefix<'a>(owner: &'a WorkspacePath, output: &WorkspacePath) -> Option<&'a Path> {
    let owner = Path::new(owner.as_str());
    let prefix = owner.parent()?;
    (owner.file_name()? == "package.json" && prefix.join(MODULE_MAP_OUTPUT) == Path::new(output.as_str())).then_some(prefix)
}

/// The caller resolves and verifies the operator-owned closure and package directory first.
pub(super) fn request(bun: &Path, checker: &Path, config: &Path, package: &Path) -> Request {
    let mut config_arg = OsString::from("--config=");
    config_arg.push(config);
    Request {
        program: bun.as_os_str().to_owned(),
        args: vec![
            config_arg,
            OsString::from("--no-env-file"),
            OsString::from("--no-install"),
            checker.as_os_str().to_owned(),
            OsString::from("--check"),
            OsString::from("--json"),
        ],
        cwd: package.to_path_buf(),
        environment: BTreeMap::new(),
        stdin: Input::Closed,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema: String,
    modules: Vec<WorkspacePath>,
    observed: Blocks,
    expected: Blocks,
}

#[derive(Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Blocks {
    imports: String,
    api_map: String,
}

impl Receipt {
    fn read(status: i32, stdout: &[u8]) -> Result<Self, GeneratedEvidenceReason> {
        let expected_match = match status {
            0 => true,
            1 => false,
            _ => return Err(GeneratedEvidenceReason::ObservationMissing),
        };
        let record = stdout
            .strip_suffix(b"\n")
            .ok_or(GeneratedEvidenceReason::ObservationMissing)?;
        let receipt: Self = serde_json::from_slice(record).map_err(|_| GeneratedEvidenceReason::ObservationMissing)?;
        if receipt.schema != SCHEMA
            || [&receipt.expected.imports, &receipt.expected.api_map]
                .into_iter()
                .any(|block| block.contains('\r'))
        {
            return Err(GeneratedEvidenceReason::ObservationMissing);
        }
        if (receipt.observed == receipt.expected) != expected_match {
            return Err(GeneratedEvidenceReason::ObservationMismatch);
        }
        Ok(receipt)
    }
}

/// Binds the bounded reply to the current regular-file bytes and independent package inventory.
pub(super) fn accept(
    status: i32,
    stdout: &[u8],
    current: ModuleMapSubject,
    modules: &[WorkspacePath],
    output: &str,
) -> Result<ModuleMapObservation, GeneratedEvidenceReason> {
    let receipt = Receipt::read(status, stdout)?;
    let observed = Blocks::in_output(output).ok_or(GeneratedEvidenceReason::OutputUnavailable)?;
    if receipt.modules.as_slice() != modules
        || receipt.observed != observed
        || current.output_digest != blake3::hash(output.as_bytes())
    {
        return Err(GeneratedEvidenceReason::ObservationMismatch);
    }

    Ok(ModuleMapObservation {
        subject: current,
        observed_blocks: receipt.observed.digest()?,
        expected_blocks: receipt.expected.digest()?,
    })
}

impl Blocks {
    fn in_output(output: &str) -> Option<Self> {
        if output.contains('\r') {
            return None;
        }
        let lines: Vec<_> = output.split('\n').collect();
        let map_start = lines.iter().position(|line| *line == MAP_START)?;
        let (before_map, map) = lines.split_at(map_start);
        let map = map.get(1..)?;
        if map.contains(&MAP_START) {
            return None;
        }
        let map_end = map.iter().position(|line| *line == MAP_END)?;
        Some(Self { imports: import_block(before_map)?, api_map: map.get(..map_end)?.join("\n") })
    }

    fn digest(&self) -> Result<blake3::Hash, GeneratedEvidenceReason> {
        let mut hasher = blake3::Hasher::new();
        for block in [&self.imports, &self.api_map] {
            let length = u64::try_from(block.len()).map_err(|_| GeneratedEvidenceReason::ObservationMismatch)?;
            hasher.update(&length.to_le_bytes());
            hasher.update(block.as_bytes());
        }
        Ok(hasher.finalize())
    }
}

fn import_block(lines: &[&str]) -> Option<String> {
    let start = lines.iter().position(|line| line.starts_with(IMPORT))?;
    let lines = lines.get(start..)?;
    let end = lines
        .iter()
        .position(|line| !line.starts_with(IMPORT))
        .unwrap_or(lines.len());
    let (block, rest) = lines.split_at(end);
    if rest.iter().any(|line| line.starts_with(IMPORT)) {
        return None;
    }
    Some(block.join("\n"))
}

#[cfg(test)]
mod tests;
