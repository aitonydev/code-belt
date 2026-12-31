//! A name that a module reaches through a glob import of another module is a name of the module
//! that declares it, so a reference through the glob reaches that declaration's file.

use crate::graph::{answer, gaps_of_kind, reaches};
use crate::keys::make_fixture;

#[test]
fn a_reference_through_a_glob_import_reaches_the_module_that_declares_the_name() {
    let root = make_fixture("rust-glob-reexports");
    let found = answer(
        root.path(),
        &["reach", "--file", "src/lifecycle.rs", "--json"],
        0,
    );
    assert_eq!(found["kind"], "answered");
    assert!(reaches(&found, "src/keys/declared.rs"), "{found}");
}

#[test]
fn a_name_that_no_glob_import_brings_in_is_still_a_gap() {
    let root = make_fixture("rust-glob-reexports");
    std::fs::write(
        root.path().join("src/keys/declared.rs"),
        "pub fn locked() -> super::Missing {\n    unimplemented!()\n}\n",
    )
    .expect("the fixture is writable");
    let found = answer(
        root.path(),
        &["reach", "--file", "src/lifecycle.rs", "--json"],
        2,
    );
    assert_eq!(gaps_of_kind(&found, "unresolved_import"), 1, "{found}");
}
