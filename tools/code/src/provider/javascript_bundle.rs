//! Verified Node language-server packages kept outside the selected workspace.
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use ait_core::program::{Platform, pins};
use ait_process::program::{ProgramError, Store};
use sha2::{Digest, Sha256};

use crate::session::NotStarted;

const NODE_RELEASE: &str = "22.23.2";
const NODE_PIN: &str = "code-node";

pub(super) struct BundlePin {
    /// The variable that names the folder of the bundle.
    pub(super) location: &'static str,
    /// The name and version of the package in the program store, where setup puts one.
    pub(super) package: Option<(&'static str, &'static str)>,
    pub(super) files: usize,
    pub(super) bytes: u64,
    pub(super) digest: [u8; 32],
}

pub(super) struct Bundle {
    pub(super) node: PathBuf,
    root: PathBuf,
}

pub(crate) enum BundleSelection {
    Unselected { configuration: &'static str },
    Selected { availability: BundleAvailability },
}

pub(crate) enum BundleAvailability {
    Available { version: String },
    MissingBundle,
    MissingNode,
    Invalid { reason: String },
}

/// Whether the environment names a bundle. It reads none of its files, so it says nothing of what
/// they hold: a start verifies them.
pub(super) fn is_selected(pin: &BundlePin) -> bool {
    std::env::var_os(pin.location).is_some()
}

/// What a selected bundle lacks, by looking for it.
pub(super) fn inspect(pin: &BundlePin, release: &str) -> BundleSelection {
    let Some(path) = std::env::var_os(pin.location) else {
        return BundleSelection::Unselected { configuration: pin.location };
    };
    BundleSelection::Selected { availability: selected_bundle(pin, release, PathBuf::from(path)) }
}

fn selected_bundle(pin: &BundlePin, release: &str, path: PathBuf) -> BundleAvailability {
    match canonical_root(pin, path) {
        Ok(_) => node_availability(release),
        Err(NotStarted::Missing) => BundleAvailability::MissingBundle,
        Err(NotStarted::Failed(reason)) => BundleAvailability::Invalid { reason },
    }
}

fn node_availability(release: &str) -> BundleAvailability {
    match node() {
        Ok(_) => BundleAvailability::Available { version: release.to_owned() },
        Err(NotStarted::Missing) => BundleAvailability::MissingNode,
        Err(NotStarted::Failed(reason)) => BundleAvailability::Invalid { reason },
    }
}

/// Looks for the bundle and its runtime, and names its release. A start checks what they hold.
pub(super) fn look(pin: &BundlePin, release: &str) -> Result<String, NotStarted> {
    canonical_root(pin, folder(pin).ok_or(NotStarted::Missing)?)?;
    node().map(|_| release.to_owned())
}

/// The folder that the caller named, or else the one that setup filled.
fn folder(pin: &BundlePin) -> Option<PathBuf> {
    std::env::var_os(pin.location)
        .map(PathBuf::from)
        .or_else(|| {
            let (name, version) = pin.package?;
            Some(Store::default_location()?.package(name, version))
        })
}

impl Bundle {
    pub(super) fn resolve(pin: &BundlePin) -> Result<Self, NotStarted> {
        Self::at(pin, folder(pin).ok_or(NotStarted::Missing)?)
    }

    fn at(pin: &BundlePin, root: PathBuf) -> Result<Self, NotStarted> {
        let root = canonical_root(pin, root)?;
        let node = node()?;
        verify_bundle(&root, pin).map_err(|error| NotStarted::Failed(refusal(pin, &error)))?;
        Ok(Self { node, root })
    }

    pub(super) fn entry(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }
}

/// Why a bundle is refused. A caller's own variable goes before the bundle that setup installed.
fn refusal(pin: &BundlePin, error: &io::Error) -> String {
    match pin.package {
        Some((_, version)) if is_selected(pin) => {
            format!(
                "{error}: {} names a folder that is not release {version}; unset it to use the one that setup installs",
                pin.location
            )
        }
        _ => error.to_string(),
    }
}

fn canonical_root(pin: &BundlePin, root: PathBuf) -> Result<PathBuf, NotStarted> {
    if !root.is_absolute() {
        return Err(NotStarted::Failed(format!(
            "{} must be an absolute path",
            pin.location
        )));
    }
    fs::canonicalize(root).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => NotStarted::Missing,
        _ => NotStarted::Failed(error.to_string()),
    })
}

pub(super) fn node() -> Result<PathBuf, NotStarted> {
    let pin = pins()
        .iter()
        .find(|pin| pin.name().as_str() == NODE_PIN && pin.version() == NODE_RELEASE)
        .ok_or(NotStarted::Missing)?;
    let (platform, store) = Platform::current()
        .zip(Store::default_location())
        .ok_or(NotStarted::Missing)?;
    store
        .verified_path(pin, platform)
        .map_err(|error| match error {
            ProgramError::Absent => NotStarted::Missing,
            other => NotStarted::Failed(other.to_string()),
        })
}

fn verify_bundle(root: &Path, pin: &BundlePin) -> io::Result<()> {
    let mut files = BTreeMap::new();
    let mut remaining = pin.bytes;
    let mut entries = 0;
    let mut data = Vec::new();
    for item in ignore::WalkBuilder::new(root)
        .standard_filters(false)
        .follow_links(false)
        .build()
    {
        let item = item.map_err(io::Error::other)?;
        entries += 1;
        if entries > pin.files * 2 {
            return Err(io::Error::other(
                "too many entries in the language-server bundle",
            ));
        }
        let kind = item
            .file_type()
            .ok_or_else(|| io::Error::other("unexpected entry in the language-server bundle"))?;
        if kind.is_dir() {
            continue;
        }
        let path = kind
            .is_file()
            .then_some(item.path())
            .filter(|_| files.len() != pin.files)
            .ok_or_else(|| io::Error::other("unexpected entry in the language-server bundle"))?;
        let (name, hash) = hash_file(root, path, &mut remaining, &mut data)?;
        files.insert(name, hash);
    }
    let mut digest = Sha256::new();
    for (name, hash) in files {
        digest.update(name);
        digest.update([0]);
        digest.update(hash);
    }
    if remaining == 0 && digest.finalize().as_slice() == pin.digest {
        Ok(())
    } else {
        Err(io::Error::other(
            "language-server bundle does not match the pinned release",
        ))
    }
}

fn hash_file(
    root: &Path,
    path: &Path,
    remaining: &mut u64,
    data: &mut Vec<u8>,
) -> io::Result<(String, sha2::digest::Output<Sha256>)> {
    let name = path
        .strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .ok_or_else(|| io::Error::other("invalid language-server bundle path"))?;
    data.clear();
    let bytes = fs::File::open(path)?
        .take(*remaining + 1)
        .read_to_end(data)?;
    *remaining = remaining
        .checked_sub(u64::try_from(bytes).map_err(io::Error::other)?)
        .ok_or_else(|| io::Error::other("language-server bundle exceeds its pinned size"))?;
    Ok((name.to_owned(), Sha256::digest(&data)))
}

#[cfg(test)]
mod tests {
    /// A bundle holds its manifest and lock, so an edit of either makes the pinned digest one that
    /// no install can reach. Whoever edits one installs the bundle again and pins what it holds.
    #[test]
    fn the_manifests_and_locks_are_the_bytes_that_the_pinned_bundles_hold() {
        let recipes: [(&[u8], &str); 6] = [
            (
                include_bytes!("../../config/angular-manifest.json"),
                "358a4a8e1859e6e5bd1c3bd6b11280eb36f8dea83029cda9d29e2d58c62edbf5",
            ),
            (
                include_bytes!("../../config/angular-lock.json"),
                "8541f336234528146cf778863f378b1424d3e5c5153911def80d8c56fcb4c930",
            ),
            (
                include_bytes!("../../config/components-manifest.json"),
                "57c36f8d07002255fd492447e6da68bf92dfa74fee8dbc0f617fd72dd146f8cd",
            ),
            (
                include_bytes!("../../config/components-lock.json"),
                "c341d612f1d503e9131f723e4fce98449da670defabc741df876d67dcc27ad2c",
            ),
            (
                include_bytes!("../../config/svelte-manifest.json"),
                "2cfdb2b82344928565cc94041b358c795a02c64874d220dca06b452903b99075",
            ),
            (
                include_bytes!("../../config/svelte-lock.json"),
                "a4e1c6be21cb76470514cc309f2f7448b89984ec391374cbbbd39dd84a95869b",
            ),
        ];
        for (bytes, pinned) in recipes {
            assert_eq!(blake3::hash(bytes).to_hex().as_str(), pinned);
        }
    }
}
