//! A name that an item-level macro invocation declares is a name of the module of the invocation,
//! whichever file defines the macro, so a full path to it reaches its user.

use crate::graph::{answer, gaps_of_kind, reaches};
use crate::keys::{make_fixture, workspace};

#[test]
fn a_full_path_to_a_name_a_macro_declares_reaches_its_user() {
    let root = make_fixture("rust-macro-names");
    let found = answer(root.path(), &["reach", "--file", "src/ids.rs", "--json"], 2);
    assert!(reaches(&found, "src/user.rs"), "{found}");
    assert!(found["value"]["closure"].is_null(), "{found}");
    assert!(
        crate::asking::list(&found["coverage"]["gaps"])
            .iter()
            .any(|gap| {
                gap["file"] == "src/ids.rs"
                    && gap["at"][0]["line"] == 1
                    && gap["reason"]
                        .as_str()
                        .is_some_and(|reason| reason.contains("module expansion"))
            }),
        "{found}"
    );
}

#[test]
fn a_name_that_no_invocation_declares_is_still_a_gap() {
    let root = make_fixture("rust-macro-names");
    std::fs::write(
        root.path().join("src/user.rs"),
        "pub fn agent() -> crate::ids::MissingName {\n    unimplemented!()\n}\n",
    )
    .expect("the fixture is writable");
    let found = answer(root.path(), &["reach", "--file", "src/ids.rs", "--json"], 2);
    assert_eq!(gaps_of_kind(&found, "unresolved_import"), 1, "{found}");
}

/// A crate whose `src/size.rs` writes its tests with a macro of its own and keeps its clock in
/// `thread_local!`, and one example that nothing names.
fn with_macro(rule: &str) -> tempfile::TempDir {
    let size = format!(
        "pub fn read(text: &str) -> usize {{ text.len() }}\nthread_local! {{ static CLOCK: u8 = 0; }}\nmacro_rules! cases {{ ($($name:ident: $text:expr,)*) => {{ {rule} }}; }}\ncases! {{ one: \"a\", }}\n"
    );
    workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname=\"sizes\"\nversion=\"0.0.0\"\nedition=\"2024\"\n",
            ),
            ("src/lib.rs", "pub mod size;\n"),
            ("src/size.rs", &size),
            ("examples/spare.rs", "fn main() {}\n"),
        ],
        true,
    )
}

#[test]
fn macros_that_write_no_module_leave_the_module_tree_complete() {
    let root = with_macro("$( #[test] fn $name() { assert_eq!(read($text), 1); } )*");
    let found = answer(
        root.path(),
        &["can-delete", "examples/spare.rs", "--json"],
        0,
    );
    assert_eq!(found["kind"], "answered", "{found}");
}

#[test]
fn a_macro_that_writes_a_module_keeps_the_module_tree_open() {
    let root = with_macro("$( mod $name; )*");
    std::fs::write(root.path().join("src/one.rs"), "").expect("the fixture is writable");
    let found = answer(
        root.path(),
        &["can-delete", "examples/spare.rs", "--json"],
        2,
    );
    assert!(gaps_of_kind(&found, "no_verdict") > 0, "{found}");
}
