//! The tests of the Rust provider that start rust-analyzer: the tier process They are modules of the crate because they set the
//! wait for loading, which the crate keeps to itself. A test fails when rust-analyzer is missing.
//!
//! Each child module holds one decision of the provider: the answers of `refs` as the server
//! loads, a rename, the gap of `uses` while it loads, and the declarations that
//! `find` and `show` read without a server.
use std::path::{Path, PathBuf};

use tempfile::TempDir;

#[path = "rust/declarations.rs"]
mod declarations;
#[path = "rust/edits.rs"]
mod edits;
#[path = "rust/hierarchy.rs"]
mod hierarchy;
#[path = "rust/inventory.rs"]
mod inventory;
#[path = "rust/loading.rs"]
mod loading;
#[path = "rust/outside.rs"]
mod outside;
#[path = "rust/refs.rs"]
mod refs;
#[path = "rust/runnables.rs"]
mod runnables;

/// The Rust fixture, copied out of the repository: rust-analyzer writes beside a workspace.
fn rust_fixture() -> TempDir {
    let crate_folder = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs this test");
    let fixture = Path::new(&crate_folder).join("tests/fixtures/rust");
    let root = tempfile::tempdir().expect("a temporary folder");
    for file in ["Cargo.toml", "Cargo.lock", "src/lib.rs", "src/shapes.rs"] {
        let target: PathBuf = root.path().join(file);
        std::fs::create_dir_all(target.parent().expect("a folder")).expect("a folder");
        std::fs::copy(fixture.join(file), target).expect("a file of the fixture");
    }
    root
}
