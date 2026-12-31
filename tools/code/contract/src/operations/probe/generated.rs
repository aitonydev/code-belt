//! The generator subject, freshness verdict and typed gaps carried by the probe.

use std::fmt;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::WorkspacePath;

/// Which generator profile the comparison qualifies.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneratorId {
    /// The import and module mapping blocks in Convex's generated API declaration.
    ConvexApiModuleMap,
}

/// The exact subject to which an admitted generator observation applies.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedSubject {
    pub generator: GeneratorId,
    /// The version of the admitted generator.
    pub version: String,
    /// SHA-256 of the admitted executable, in lowercase hexadecimal.
    pub executable_sha256: String,
    /// The manifest of the package that owns the projection.
    pub owner: WorkspacePath,
    /// BLAKE3 identity of the verified input snapshot, including the admitted checker closure.
    pub source_snapshot: String,
    pub output: WorkspacePath,
    /// BLAKE3 digest of the full output file.
    pub output_digest: String,
}

/// Whether the observed and expected module-map blocks agree for the same subject.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedVerdict {
    Fresh,
    Stale,
}

impl fmt::Display for GeneratedVerdict {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Fresh => "fresh",
            Self::Stale => "stale",
        })
    }
}

/// Why the generator comparison could not yield a verdict.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GeneratedEvidenceReason {
    ConfigurationUnavailable { file: WorkspacePath },
    UnsupportedConfiguration { file: WorkspacePath },
    OutputUnavailable,
    ObservationMissing,
    ObservationMismatch,
}

impl fmt::Display for GeneratedEvidenceReason {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConfigurationUnavailable { file } => write!(out, "could not read {file}"),
            Self::UnsupportedConfiguration { file } => {
                write!(out, "{file} does not declare the supported Convex layout")
            }
            Self::OutputUnavailable => out.write_str("could not read the generated output"),
            Self::ObservationMissing => out.write_str("missing trusted Convex module-map observation"),
            Self::ObservationMismatch => out.write_str("the generator evidence describes a different subject"),
        }
    }
}
