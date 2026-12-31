//! Reconstruct the locally patched exporter from its published crate archive.
use sha2::Digest;
use std::{
    ffi::OsString,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const ARCHIVE: &str = "370ea535e62abb395eb3fdf81d1345eb98bb7aca01d1f2dceeb3a8d00d54e7a7";
const PATCH: &str = "bd662aa0050ca42f34e6e4159a9b7e708f4f381a7650794afa3f8dc2070e71a9";
const LICENSE: &str = "9ec86f39e235fcd35e6d91ef3fd4d6b88e5763f3ce1e296c222969986b6f6475";

pub(super) fn verify(folder: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let scratch = tempfile::tempdir()?;
    let rebuilt = rebuild(folder, scratch.path())?;
    compare_sources(folder, &rebuilt)?;
    require_digest(&folder.join("LICENSE"), LICENSE)?;
    (fs::read_to_string(folder.join("rustfmt.toml"))? == "edition = \"2024\"\n")
        .then_some(())
        .ok_or("rustfmt.toml differs")?;
    let format = Command::new("rustfmt")
        .args(["--check", "--edition", "2024", "--config-path"])
        .arg(folder.join("rustfmt.toml"))
        .arg(rebuilt.join("src/effect.rs"))
        .arg(rebuilt.join("src/generic_types.rs"))
        .arg(rebuilt.join("src/primitives.rs"))
        .arg(rebuilt.join("tests/serde_flatten.rs"))
        .output()?;
    format
        .status
        .success()
        .then_some(())
        .ok_or("ait-tools.patch is not formatted with the pinned rustfmt")?;
    Ok(())
}

/// The published crate with the patch applied, unpacked in `scratch`.
fn rebuild(folder: &Path, scratch: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let archive = folder.join("upstream.crate");
    require_digest(&archive, ARCHIVE)?;
    let bytes = fs::read(&archive)?;
    tar::Archive::new(flate2::read::GzDecoder::new(bytes.as_slice())).unpack(scratch)?;
    let rebuilt = scratch.join("specta-effect-0.0.1");
    let patch_file = folder.join("ait-tools.patch");
    require_digest(&patch_file, PATCH)?;
    let applied = Command::new("patch")
        .args(["-p1", "-i"])
        .arg(&patch_file)
        .stdin(Stdio::null())
        .current_dir(&rebuilt)
        .output()?;
    applied.status.success().then_some(()).ok_or_else(|| {
        format!(
            "ait-tools.patch replay failed: {}",
            String::from_utf8_lossy(&applied.stderr)
        )
    })?;
    Ok(rebuilt)
}

/// Every vendored source and manifest equals the rebuilt one, and no file is missing or extra.
fn compare_sources(folder: &Path, rebuilt: &Path) -> Result<(), Box<dyn std::error::Error>> {
    for directory in ["src", "tests"] {
        let expected = source_names(&rebuilt.join(directory))?;
        (source_names(&folder.join(directory))? == expected)
            .then_some(())
            .ok_or_else(|| format!("{directory}: vendored source inventory differs"))?;
        for name in expected {
            equal_file(folder, rebuilt, &Path::new(directory).join(name))?;
        }
    }
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "Cargo.toml.orig",
        "README.md",
        ".cargo_vcs_info.json",
    ]
    .map(Path::new)
    {
        equal_file(folder, rebuilt, path)?;
    }
    Ok(())
}

fn equal_file(vendored: &Path, rebuilt: &Path, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    (fs::read(vendored.join(path))? == fs::read(rebuilt.join(path))?)
        .then_some(())
        .ok_or_else(|| {
            format!(
                "{}: vendored source differs from archive plus patch",
                path.display()
            )
            .into()
        })
}

fn require_digest(path: &Path, expected: &str) -> Result<(), Box<dyn std::error::Error>> {
    let actual = digest(&fs::read(path)?)?;
    (actual == expected).then_some(()).ok_or_else(|| {
        format!(
            "{}: expected SHA-256 {expected}, got {actual}",
            path.display()
        )
        .into()
    })
}

fn source_names(folder: &Path) -> io::Result<Vec<OsString>> {
    let mut names = fs::read_dir(folder)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

fn digest(bytes: &[u8]) -> Result<String, std::fmt::Error> {
    let mut text = String::with_capacity(64);
    for byte in sha2::Sha256::digest(bytes) {
        write!(text, "{byte:02x}")?;
    }
    Ok(text)
}
