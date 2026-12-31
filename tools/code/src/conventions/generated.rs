//! Profile discovery and comparison of independently admitted generator evidence.

use std::path::Path;

use ait_core::program::Sha256;
use code_contract::{Gap, GeneratedEvidenceReason, GeneratedSubject, GeneratedVerdict, GeneratorId, Refusal, WorkspacePath};
use serde::Deserialize;

use super::packages;
use crate::workspace;

mod checker;
mod inputs;
mod receipt;

const MODULE_MAP_OUTPUT: &str = "convex/_generated/api.d.ts";

/// The locally discovered output for one package, before consulting trusted evidence.
pub(crate) struct ModuleMap {
    pub(crate) owner: WorkspacePath,
    pub(crate) artifact: Result<WorkspacePath, GeneratedEvidenceReason>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct GeneratorIdentity {
    id: GeneratorId,
    version: String,
    executable_sha256: Sha256,
}

/// The admitted input and output bytes to which a module-map comparison applies.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ModuleMapSubject {
    generator: GeneratorIdentity,
    owner: WorkspacePath,
    artifact: WorkspacePath,
    source_snapshot: blake3::Hash,
    output_digest: blake3::Hash,
}

struct ModuleMapObservation {
    subject: ModuleMapSubject,
    observed_blocks: blake3::Hash,
    expected_blocks: blake3::Hash,
}

/// The caller admits the observation separately from the current subject. The two blocks can
/// be compared only when both readings describe the same generator, inputs and output.
fn compare(
    current: &ModuleMapSubject,
    observation: Option<&ModuleMapObservation>,
) -> Result<GeneratedVerdict, GeneratedEvidenceReason> {
    let observation = observation.ok_or(GeneratedEvidenceReason::ObservationMissing)?;
    if observation.subject != *current {
        return Err(GeneratedEvidenceReason::ObservationMismatch);
    }
    if observation.observed_blocks == observation.expected_blocks {
        Ok(GeneratedVerdict::Fresh)
    } else {
        Ok(GeneratedVerdict::Stale)
    }
}

#[derive(Deserialize)]
struct ConvexConfiguration {
    functions: String,
}

impl ConvexConfiguration {
    fn admitted(&self) -> bool {
        matches!(self.functions.as_str(), "convex" | "convex/")
    }
}

/// This projection is separate from schema, component and deployment generation.
pub(crate) fn convex_module_maps(
    root: &Path,
    scope: Option<&WorkspacePath>,
    stop: &dyn Fn() -> bool,
) -> (Vec<ModuleMap>, Vec<Gap>) {
    let (enabled, mut gaps) = packages::declared(root, stop);
    let mut maps = Vec::new();
    let selected = scope.map_or_else(|| Path::new(""), |scope| Path::new(scope.as_str()));
    let candidates = enabled
        .required
        .iter()
        .filter(|package| package.framework.package == "convex")
        .filter(|package| selected.starts_with(&package.directory) || package.directory.starts_with(selected));
    for package in candidates.take_while(|_| !stop()) {
        match read_owner(root, &package.directory) {
            Ok(map) => maps.extend(Some(map).filter(|map| map.artifact.is_err() || selects(scope, &package.directory))),
            Err(gap) => gaps.push(gap),
        }
    }
    if stop() {
        gaps.push(Gap::ScanInterrupted { reason: "framework generator admission was cancelled".to_owned() });
    }
    maps.sort_by(|left, right| left.owner.cmp(&right.owner));
    (maps, gaps)
}

fn selects(scope: Option<&WorkspacePath>, directory: &Path) -> bool {
    let Some(scope) = scope else {
        return true;
    };
    let scope = Path::new(scope.as_str());
    let functions = directory.join("convex");
    functions.starts_with(scope)
        || scope.starts_with(&functions)
        || scope == directory.join("package.json")
        || scope == directory.join("convex.json")
}

fn read_owner(root: &Path, directory: &Path) -> Result<ModuleMap, Gap> {
    let manifest = directory.join("package.json");
    let owner = path(&manifest)?;
    let config = path(&directory.join("convex.json"))?;
    match workspace::text(root, &config) {
        Ok(text) => module_map(directory, owner, config, &text),
        Err(_) => Ok(ModuleMap { owner, artifact: Err(GeneratedEvidenceReason::ConfigurationUnavailable { file: config }) }),
    }
}

fn module_map(directory: &Path, owner: WorkspacePath, config: WorkspacePath, text: &str) -> Result<ModuleMap, Gap> {
    // Only the explicitly configured layout of the admitted module-map profile is known.
    if !serde_json::from_str::<ConvexConfiguration>(text).is_ok_and(|config| config.admitted()) {
        return Ok(ModuleMap { owner, artifact: Err(GeneratedEvidenceReason::UnsupportedConfiguration { file: config }) });
    }
    Ok(ModuleMap { owner, artifact: Ok(path(&directory.join(MODULE_MAP_OUTPUT))?) })
}

fn path(path: &Path) -> Result<WorkspacePath, Gap> {
    path.to_str()
        .and_then(|name| WorkspacePath::parse(name).ok())
        .ok_or_else(|| {
            super::unavailable(
                "Convex module-map path",
                "admit a UTF-8 path inside the workspace".to_owned(),
            )
        })
}

pub(crate) fn read(
    root: &Path,
    owner: &WorkspacePath,
    output: &WorkspacePath,
    digest: blake3::Hash,
    stop: &dyn Fn() -> bool,
) -> Result<(GeneratedSubject, GeneratedVerdict, workspace::Digests), GeneratedEvidenceReason> {
    let (current, observation, read) = observe(root, owner, output, stop)?;
    let (subject, verdict) = classify(owner, output, digest, current, Some(&observation))?;
    Ok((subject, verdict, read))
}

pub(crate) fn snapshot(root: &Path, read: &workspace::Digests) -> Result<String, Refusal> {
    if let Some((file, _)) = read
        .iter()
        .find(|(file, expected)| inputs::digest(root, file).as_ref() != Some(*expected))
    {
        return Err(Refusal::SnapshotChanged { file: file.clone() });
    }
    Ok(workspace::snapshot_name(read))
}

pub(crate) fn output_text(root: &Path, output: &WorkspacePath) -> Result<String, GeneratedEvidenceReason> {
    inputs::output(root, output)
}

fn observe(
    root: &Path,
    owner: &WorkspacePath,
    output: &WorkspacePath,
    stop: &dyn Fn() -> bool,
) -> Result<(ModuleMapSubject, ModuleMapObservation, workspace::Digests), GeneratedEvidenceReason> {
    let prefix = receipt::package_prefix(owner, output).ok_or(GeneratedEvidenceReason::ObservationMismatch)?;
    let package = inputs::package(root, prefix)?;
    let checker = checker::Checker::resolve(root)?;
    let before = inputs::capture(&package, prefix, stop)?;
    let (status, response) = checker.run(&package, stop)?;
    checker.verify_closure()?;
    let current = inputs::capture(&package, prefix, stop)?;
    if before != current {
        return Err(GeneratedEvidenceReason::ObservationMismatch);
    }
    let subject = module_map_subject(owner, output, &current)?;
    let observation = receipt::accept(
        status,
        &response,
        subject.clone(),
        &current.modules,
        &current.output,
    )?;
    Ok((subject, observation, current.read))
}

fn module_map_subject(
    owner: &WorkspacePath,
    output: &WorkspacePath,
    inputs: &inputs::Inputs,
) -> Result<ModuleMapSubject, GeneratedEvidenceReason> {
    let executable_sha256 = Sha256::new(checker::BUN_SHA256).map_err(|_| GeneratedEvidenceReason::ObservationMissing)?;
    Ok(ModuleMapSubject {
        generator: GeneratorIdentity {
            id: GeneratorId::ConvexApiModuleMap,
            version: checker::REVISION.to_owned(),
            executable_sha256,
        },
        owner: owner.clone(),
        artifact: output.clone(),
        source_snapshot: checker::bind_closure(inputs.source),
        output_digest: blake3::hash(inputs.output.as_bytes()),
    })
}

fn classify(
    owner: &WorkspacePath,
    output: &WorkspacePath,
    digest: blake3::Hash,
    current: ModuleMapSubject,
    observation: Option<&ModuleMapObservation>,
) -> Result<(GeneratedSubject, GeneratedVerdict), GeneratedEvidenceReason> {
    if current.owner != *owner || current.artifact != *output || current.output_digest != digest {
        return Err(GeneratedEvidenceReason::ObservationMismatch);
    }
    let freshness = compare(&current, observation)?;
    Ok((
        GeneratedSubject {
            generator: current.generator.id,
            version: current.generator.version,
            executable_sha256: current.generator.executable_sha256.as_str().to_owned(),
            owner: current.owner,
            source_snapshot: current.source_snapshot.to_hex().to_string(),
            output: current.artifact,
            output_digest: current.output_digest.to_hex().to_string(),
        },
        freshness,
    ))
}

#[cfg(test)]
#[path = "../../tests/process/internal/generated_packages.rs"]
mod process;
#[cfg(test)]
mod tests;
