//! Pinned program values, their validation and the catalogue of the pins that tools share.

mod catalogue;

pub use catalogue::{accepted_pins, expected_version, pins};

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use specta::Type;

macro_rules! checked_text {
    ($type:ident, $schema:literal, $doc:literal, $rule:expr, $why:literal, $rules:expr) => {
        #[doc = $doc]
        #[derive(Clone, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
        #[serde(rename = $schema, try_from = "String", into = "String")]
        pub struct $type(String);

        impl $type {
            /// The portable validation rules used by contract projections.
            pub const WIRE_RULES: &'static [crate::Rule] = $rules;
            /// Admits text that meets this value's contract rule.
            pub fn new(text: impl Into<String>) -> Result<Self, String> {
                let text = text.into();
                if !($rule)(&text) {
                    return Err(format!("{} {}", text, $why));
                }
                Ok(Self(text))
            }

            /// Returns the admitted text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $type {
            type Error = String;
            fn try_from(text: String) -> Result<Self, Self::Error> {
                Self::new(text)
            }
        }

        impl From<$type> for String {
            fn from(value: $type) -> Self {
                value.0
            }
        }

        impl fmt::Display for $type {
            fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
                out.write_str(&self.0)
            }
        }
    };
}

fn valid_id(text: &str) -> bool {
    let bytes = text.as_bytes();
    (1..=64).contains(&bytes.len())
        && bytes.first().is_some_and(u8::is_ascii_lowercase)
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        && !text.contains("--")
        && !text.ends_with('-')
}

checked_text!(
    ToolName,
    "ToolName",
    "Names one analysis tool in the lock file.",
    valid_id,
    "is not 1 to 64 lower-case letters or digits joined by single hyphens, starting with a letter",
    &[
        crate::Rule::MinLength(1),
        crate::Rule::MaxLength(64),
        crate::Rule::Pattern(r"^[a-z][a-z0-9]*(?:-[a-z0-9]+)*(?![\s\S])")
    ]
);

checked_text!(
    Sha256,
    "ShaDigest",
    "Identifies release bytes by their SHA-256 digest.",
    |text: &str| text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
    "is not a lower-case 64-character SHA-256 digest",
    &[
        crate::Rule::MinLength(64),
        crate::Rule::MaxLength(64),
        crate::Rule::Pattern(r"^[0-9a-f]{64}(?![\s\S])")
    ]
);

/// Names a supported release platform.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
#[specta(inline)]
pub enum Platform {
    /// 64-bit Linux on x86.
    LinuxX64,
    /// 64-bit macOS on Apple silicon.
    MacosArm64,
}

impl Platform {
    /// The platform that this program was built for, when it is one with release files.
    #[must_use]
    pub const fn current() -> Option<Self> {
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Self::LinuxX64)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Self::MacosArm64)
        } else {
            None
        }
    }
}

/// Names how a tool release is packaged.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
pub enum ArchiveForm {
    /// A gzip-compressed tar archive.
    #[serde(rename = "tar.gz")]
    TarGz,
    /// A ZIP archive.
    #[serde(rename = "zip")]
    Zip,
}

/// Says whether the program of a pinned tool is in the store, and whether it is still the
/// program that was installed.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallState {
    /// The store holds no program for this pin.
    Absent,
    /// The program is the one that was installed.
    Intact,
    /// The program differs from the one that was installed.
    Changed,
}

/// Describes one release archive and the program inside it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "ReleaseFileOnTheWire")]
pub struct ReleaseFile {
    url: String,
    sha256: Sha256,
    #[serde(
        serialize_with = "crate::serialize_safe",
        deserialize_with = "crate::deserialize_safe"
    )]
    #[specta(type = crate::SafeU64)]
    bytes: u64,
    form: ArchiveForm,
    program: String,
}

impl ReleaseFile {
    /// Admits a secure archive URL and a relative program path without parent components.
    pub fn new(url: String, sha256: Sha256, bytes: u64, form: ArchiveForm, program: String) -> Result<Self, String> {
        let path = Path::new(&program);
        if !url.starts_with("https://") {
            return Err(format!("release URL {url:?} does not start with https://"));
        }
        if program.is_empty() || path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
            return Err(format!(
                "release program path {program:?} is not relative without a .. part"
            ));
        }
        Ok(Self { url, sha256, bytes, form, program })
    }
    /// Returns the archive URL, which names the upstream of the pin.
    pub fn url(&self) -> &str {
        &self.url
    }
    /// Returns the archive's expected digest.
    pub const fn sha256(&self) -> &Sha256 {
        &self.sha256
    }
    /// Returns the archive size in bytes.
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }
    /// Returns the archive format.
    pub const fn form(&self) -> ArchiveForm {
        self.form
    }
    /// Returns the relative path of the program inside the archive.
    pub fn program(&self) -> &str {
        &self.program
    }
}

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[specta(inline)]
struct ReleaseFileOnTheWire {
    url: String,
    sha256: Sha256,
    #[serde(
        serialize_with = "crate::serialize_safe",
        deserialize_with = "crate::deserialize_safe"
    )]
    #[specta(type = crate::SafeU64)]
    bytes: u64,
    form: ArchiveForm,
    program: String,
}

impl TryFrom<ReleaseFileOnTheWire> for ReleaseFile {
    type Error = String;
    fn try_from(wire: ReleaseFileOnTheWire) -> Result<Self, Self::Error> {
        Self::new(wire.url, wire.sha256, wire.bytes, wire.form, wire.program)
    }
}

/// Pins one analysis tool version and its release files.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "ToolPinOnTheWire")]
pub struct ToolPin {
    name: ToolName,
    version: String,
    files: BTreeMap<Platform, ReleaseFile>,
}

impl ToolPin {
    /// Admits a non-empty version with at least one supported release file.
    pub fn new(name: ToolName, version: String, files: BTreeMap<Platform, ReleaseFile>) -> Result<Self, String> {
        if version.is_empty() || version.contains(['/', '\\']) || matches!(version.as_str(), "." | "..") {
            return Err(format!("tool pin {name} version is not one path part"));
        }
        if files.is_empty() {
            return Err(format!("tool pin {name} has no release files"));
        }
        Ok(Self { name, version, files })
    }
    /// Returns the pinned tool name.
    pub const fn name(&self) -> &ToolName {
        &self.name
    }
    /// Returns the pinned version.
    pub fn version(&self) -> &str {
        &self.version
    }
    /// Returns the release file for each supported platform.
    pub const fn files(&self) -> &BTreeMap<Platform, ReleaseFile> {
        &self.files
    }
}

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[specta(inline)]
struct ToolPinOnTheWire {
    name: ToolName,
    version: String,
    files: BTreeMap<Platform, ReleaseFile>,
}

impl TryFrom<ToolPinOnTheWire> for ToolPin {
    type Error = String;
    fn try_from(wire: ToolPinOnTheWire) -> Result<Self, Self::Error> {
        Self::new(wire.name, wire.version, wire.files)
    }
}

/// Describes one installed tool and whether this call fetched it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstalledTool {
    pub name: ToolName,
    /// Pinned version.
    pub version: String,
    /// Full path to the installed program.
    pub path: String,
    /// Whether this call fetched the archive.
    pub fetched: bool,
}

/// Names a tool installation gap.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum InstallToolsGap {
    /// The lock has no archive for this platform.
    NoFileForPlatform {
        tool: ToolName,
        /// Requested platform.
        platform: Platform,
    },
    /// The archive could not be fetched.
    DownloadFailed {
        tool: ToolName,
        /// Requested archive URL.
        url: String,
        /// Why the fetch failed.
        reason: String,
    },
    /// The downloaded archive had another digest.
    DigestDiffers {
        tool: ToolName,
        /// Digest in the lock file.
        expected: Sha256,
        /// Digest found in the archive.
        found: Sha256,
    },
    /// The archive did not contain its named program.
    ProgramMissing {
        tool: ToolName,
        /// Program path expected inside the archive.
        program: String,
    },
}
