//! The test of the session that starts a program: the native program of the pinned tsrs. It is
//! of the tier process, which a push runs. It is a
//! module of the crate because it calls what the crate keeps to itself.
use super::native_beside;

/// The pinned package has the layout that `native_beside` reads. When a new version of
/// tsrs moves its native program, this test fails, and every question pays for Node again
/// until the lookup follows.
#[test]
fn the_pinned_tsrs_package_holds_its_native_program_where_code_looks() {
    // Cargo names the folder of this crate when the test runs. The folder that the compiler
    // saw can be gone: the head gate runs a compiled test for a new copy of the repository.
    let crate_folder = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs this test");
    let launcher = std::path::Path::new(&crate_folder)
        .ancestors()
        .nth(2)
        .expect("the root of the repository")
        .join("node_modules/.bin/tsrs");
    assert!(
        launcher.is_file(),
        "the pinned tsrs is missing at {}; run `bun install --frozen-lockfile`",
        launcher.display()
    );
    let native = native_beside(&launcher).expect("one native program beside the script");
    let version = std::process::Command::new(&native)
        .arg("--version")
        .output()
        .expect("run the native program");
    assert!(
        String::from_utf8_lossy(&version.stdout).contains("tsrs 7.1.0"),
        "{} is not the pinned version",
        native.display()
    );
}

#[path = "lifetime.rs"]
mod lifetime;
