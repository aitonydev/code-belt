//! The receipts of applied changes. A receipt keeps each prior file's bytes and mode and records
//! whether each path is present before and after the change. It lives in the user's state folder,
//! never in the checkout, and a successful change keeps it for recovery. The bytes are source of the
//! user's projects, so only the user can read them, and the oldest receipts go when all of them
//! together pass a budget.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use code_contract::{ChangePlan, ChangeRefusal, Refusal};

use super::refused;
use serde::{Deserialize, Serialize};

/// The folder under the user's state folder that holds every receipt.
const FOLDER: &str = "code-belt/receipts";

/// The most bytes that the receipts may hold together, 256 MiB.
const BUDGET_BYTES: u64 = 256 * 1024 * 1024;

/// A receipt written within this time stays whatever the budget says: its change may still be undone.
const RECENT: Duration = Duration::from_hours(24);

/// The folder that holds the receipts of one user.
pub(crate) struct Receipts {
    root: PathBuf,
}

impl Receipts {
    /// The receipts folder for the given values of `XDG_STATE_HOME` and `HOME`. A relative value
    /// is ignored, as the XDG base directory specification says. With neither, nothing can be
    /// kept, so the change is refused before any write.
    pub(super) fn locate(state: Option<PathBuf>, home: Option<PathBuf>) -> Result<Self, Refusal> {
        let base = state
            .filter(|path| path.is_absolute())
            .or_else(|| {
                home.filter(|path| path.is_absolute())
                    .map(|path| path.join(".local/state"))
            })
            .ok_or_else(|| not_written("neither XDG_STATE_HOME nor HOME is an absolute folder".to_owned()))?;
        Ok(Self { root: base.join(FOLDER) })
    }

    /// The receipts folder of the process's environment.
    pub(crate) fn from_env() -> Result<Self, Refusal> {
        Self::locate(
            std::env::var_os("XDG_STATE_HOME").map(PathBuf::from),
            std::env::var_os("HOME").map(PathBuf::from),
        )
    }

    /// Creates the folder of one receipt. It refuses an identifier that already names a receipt,
    /// so that no receipt is overwritten.
    pub(crate) fn create(&self, id: &str) -> Result<Receipt, Refusal> {
        let dir = self.root.join(id);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.root)
            .and_then(|()| fs::DirBuilder::new().mode(0o700).create(&dir))
            .map_err(|error| not_written(error.to_string()))?;
        self.trim(&dir, BUDGET_BYTES, RECENT);
        Ok(Receipt { dir, id: id.to_owned() })
    }

    /// Removes the oldest receipts while all of them pass the budget. The new receipt gives the time
    /// that ages are measured against. A receipt that cannot be measured or removed stays.
    fn trim(&self, new: &Path, budget: u64, recent: Duration) {
        let Ok(now) = fs::metadata(new).and_then(|new| new.modified()) else {
            return;
        };
        let kept = self.oldest_first();
        let total: u64 = kept.iter().map(|(_, bytes, _)| bytes).sum();
        let mut over = total.saturating_sub(budget);
        let old = |written: SystemTime| now.duration_since(written).is_ok_and(|age| age >= recent);
        for (_, bytes, path) in kept.iter().take_while(|(written, ..)| old(*written)) {
            if over > 0 && fs::remove_dir_all(path).is_ok() {
                over = over.saturating_sub(*bytes);
            }
        }
    }

    /// Each receipt with the time it was written and its size.
    fn oldest_first(&self) -> Vec<(SystemTime, u64, PathBuf)> {
        let mut kept: Vec<_> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let (bytes, newest) = crate::cache::measure(&path);
                Some((newest?, bytes, path))
            })
            .collect();
        kept.sort();
        kept
    }
}

/// The receipt of one change: its folder, which this process created.
pub(crate) struct Receipt {
    dir: PathBuf,
    id: String,
}

impl Receipt {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// Keeps the bytes that the write of one planned file replaces.
    pub(crate) fn keep(&self, index: usize, bytes: &[u8]) -> io::Result<()> {
        write_new(&self.dir.join(bytes_name(index)), bytes)
    }

    /// Records the manifest. It is written after every kept file and before any write.
    pub(crate) fn record(&self, manifest: &Manifest) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(manifest).map_err(io::Error::other)?;
        write_new(&self.dir.join("manifest.json"), &bytes)
    }

    /// Removes the folder of a change that wrote no file.
    pub(crate) fn discard(self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The manifest of one receipt: each changed path with its before and after presence, digest and
/// mode, plus the receipt file that keeps its prior bytes when it existed.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Manifest {
    pub(crate) id: String,
    /// The admitted root of the checkout that the change wrote. Legacy receipts lack this field.
    #[serde(default)]
    root: Option<CheckoutRoot>,
    pub(crate) files: Vec<Kept>,
    /// The folders that the change creates for its files, parents first. A recovery removes them
    /// while they are empty; a receipt of an older change has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) folders: Vec<code_contract::WorkspacePath>,
}

/// A native checkout path. JSON text covers the usual case, and Unix path bytes preserve other roots.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum CheckoutRoot {
    Text(String),
    Bytes(Vec<u8>),
}

impl CheckoutRoot {
    fn matches(&self, root: &Path) -> bool {
        match self {
            Self::Text(path) => Path::new(path) == root,
            Self::Bytes(bytes) => root.as_os_str().as_bytes() == bytes.as_slice(),
        }
    }
}

impl Manifest {
    pub(super) fn new(root: &Path, id: String, files: Vec<Kept>, folders: Vec<code_contract::WorkspacePath>) -> Self {
        let root = root.to_str().map_or_else(
            || CheckoutRoot::Bytes(root.as_os_str().as_bytes().to_owned()),
            |path| CheckoutRoot::Text(path.to_owned()),
        );
        Self { id, root: Some(root), files, folders }
    }

    /// Checks ownership before recovery examines or clears any staged file.
    pub(super) fn admit_recovery(&self, root: &Path) -> Result<(), Refusal> {
        let refusal = match &self.root {
            Some(recorded) if recorded.matches(root) => return Ok(()),
            Some(_) => ChangeRefusal::ReceiptWrongWorkspace { receipt: self.id.clone() },
            None => ChangeRefusal::ReceiptWithoutWorkspace {
                receipt: self.id.clone(),
                reason: "inspect the kept bytes in the receipt and restore manually in the original checkout".to_owned(),
            },
        };
        Err(refused(refusal))
    }
}

/// One path transition in a manifest.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Kept {
    pub(crate) file: String,
    /// The BLAKE3 digest before the change when the path was present, in lowercase hexadecimal.
    #[serde(default)]
    pub(crate) before: Option<String>,
    /// The BLAKE3 digest after the change when the path is present, in lowercase hexadecimal.
    #[serde(default)]
    pub(crate) after: Option<String>,
    /// The receipt file that holds the prior bytes when the path was present.
    #[serde(default)]
    pub(crate) bytes: Option<String>,
    /// The permission bits before the change, when this receipt records file metadata.
    #[serde(default)]
    pub(crate) before_mode: Option<u32>,
    /// The permission bits after the change, when a file is present.
    #[serde(default)]
    pub(crate) after_mode: Option<u32>,
    /// Whether the manifest records the full before and after modes.
    #[serde(default)]
    pub(crate) metadata_recorded: bool,
}

/// The identifier of the receipt of a plan: a digest of the plan and of this process, so that
/// two changes never share a folder. A plan that cannot be encoded has no identifier.
pub(crate) fn receipt_id(plan: &ChangePlan) -> Result<String, serde_json::Error> {
    let mut hasher = blake3::Hasher::new();
    serde_json::to_writer(&mut hasher, plan)?;
    hasher.update(&std::process::id().to_le_bytes());
    Ok(hasher.finalize().to_hex().as_str()[..32].to_owned())
}

/// The name of the file that keeps the bytes of the planned file with this index.
pub(crate) fn bytes_name(index: usize) -> String {
    format!("{index}.bytes")
}

/// The staging file that a change writes beside the file with this index of its receipt.
pub(crate) fn staging_name(receipt: &str, index: usize) -> String {
    format!(".code-{receipt}-{index}.tmp")
}

/// The staging file that a recovery writes beside the file with this index of its receipt.
pub(crate) fn recover_staging_name(receipt: &str, index: usize) -> String {
    format!(".code-recover-{receipt}-{index}.tmp")
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

const fn not_written(reason: String) -> Refusal {
    refused(ChangeRefusal::ReceiptNotWritten { reason })
}

#[cfg(test)]
#[path = "../../tests/process/internal/change_receipts.rs"]
mod process;
#[cfg(test)]
#[path = "receipt_tests.rs"]
mod tests;

impl Receipts {
    /// The manifest of a receipt, read from its folder. The identifier is checked before it names a
    /// folder, and each kept file must name the bytes that its position gives it.
    pub(crate) fn manifest(&self, id: &str) -> Result<Manifest, Refusal> {
        if !is_receipt_id(id) {
            return Err(unknown(id));
        }
        let text = fs::read(self.root.join(id).join("manifest.json")).map_err(|_| unknown(id))?;
        let manifest: Manifest = serde_json::from_slice(&text).map_err(|_| unknown(id))?;
        let well_formed = manifest.id == id
            && manifest.files.iter().enumerate().all(|(index, kept)| {
                let expected_bytes = kept.before.as_ref().map(|_| bytes_name(index));
                kept.bytes.as_deref() == expected_bytes.as_deref()
                    && kept.before_mode.is_none_or(|mode| mode & !0o7777 == 0)
                    && kept.after_mode.is_none_or(|mode| mode & !0o7777 == 0)
                    && (!kept.metadata_recorded
                        || (kept.before.is_some() == kept.before_mode.is_some()
                            && kept.after.is_some() == kept.after_mode.is_some()))
                    && kept
                        .before
                        .as_ref()
                        .is_none_or(|digest| blake3::Hash::from_hex(digest).is_ok())
                    && kept
                        .after
                        .as_ref()
                        .is_none_or(|digest| blake3::Hash::from_hex(digest).is_ok())
                    && (kept.before.is_some() || kept.after.is_some())
            });
        if well_formed {
            Ok(manifest)
        } else {
            Err(unknown(id))
        }
    }

    /// The bytes that a receipt kept for one file, if they still have the digest that it recorded.
    pub(crate) fn kept_bytes(&self, id: &str, kept: &Kept) -> Result<Vec<u8>, Refusal> {
        let Some(name) = &kept.bytes else {
            return Err(unknown(id));
        };
        let Some(before) = &kept.before else {
            return Err(unknown(id));
        };
        let bytes = fs::read(self.root.join(id).join(name)).map_err(|_| unknown(id))?;
        if blake3::hash(&bytes).to_hex().as_str() == before {
            Ok(bytes)
        } else {
            Err(unknown(id))
        }
    }
}

/// A receipt identifier: 32 lowercase hexadecimal digits, the prefix of a BLAKE3 digest.
fn is_receipt_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn unknown(id: &str) -> Refusal {
    refused(ChangeRefusal::ReceiptUnknown { receipt: id.to_owned() })
}
