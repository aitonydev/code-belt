//! The rename of the Rust provider: the server gives edits, and no error, for a new name that
//! another function of the same file already holds.

use crate::clock::Monotonic;
use code_contract::WorkspacePath;

use super::rust_fixture;
use crate::LOAD_BOUND;

#[test]
fn the_server_gives_edits_and_no_error_for_a_rename_onto_a_taken_name() {
    use crate::provider::{Language, Provider};
    use crate::workspace;

    let root = rust_fixture();
    let workspace = std::fs::canonicalize(root.path()).expect("the fixture");
    let file = WorkspacePath::parse("src/lib.rs").expect("a path");
    let (scan, _) = workspace::scan(&workspace, "helper", None, Language::Rust).expect("a scan");
    let declaration = scan.candidates[&file]
        .occurrences
        .iter()
        .find(|occurrence| occurrence.declares)
        .cloned()
        .expect("the declaration of helper");
    let mut provider = Provider::start(
        &workspace,
        Language::Rust.profile(),
        LOAD_BOUND,
        &|| false,
        &Monotonic,
    )
    .unwrap_or_else(|_| panic!("rust-analyzer starts"));
    // `never_used` is declared in the same file: the rename joins two functions.
    let crate::provider::Renamed { edits, files, gaps } = provider
        .rename(
            &file,
            &declaration,
            "never_used",
            &scan.candidates,
            (&|| Err(crate::provider::cannot_rename()), &|| false),
        )
        .unwrap_or_else(|_| panic!("the server answers the rename"));
    assert_eq!(edits.get(&file).map(Vec::len), Some(2));
    assert!(gaps.is_empty(), "{gaps:?}");
    assert!(files.is_empty(), "renaming a function renames no file");
}

#[test]
fn a_switched_off_path_into_the_standard_library_leaves_no_gap_and_another_one_does() {
    let root = rust_fixture();
    let of = |path: &str| {
        let source = format!(
            "use std::collections::{{btree_map, BTreeMap}};\npub struct Iter;\npub fn made() -> (Iter, BTreeMap<u8, u8>) {{ (Iter, BTreeMap::new()) }}\n#[cfg(windows)]\npub type Off<'a> = {path}::Iter<'a, u8, u8>;\n#[cfg(not(windows))]\npub type On<'a> = btree_map::Iter<'a, u8, u8>;\n"
        );
        std::fs::write(root.path().join("src/lib.rs"), source).expect("the source");
        let code = opened(root.path());
        let request = serde_json::from_value(serde_json::json!({
            "target": { "kind": "symbol", "file": "src/lib.rs", "name": ["Iter"] }, "newName": "Walk", "apply": false,
        }))
        .expect("a rename");
        code.change_rename(&request, || false)
    };
    let settled = of("btree_map");
    assert!(
        matches!(settled, ait_core::Outcome::Answered { .. }),
        "{settled:?}"
    );
    let open = of("elsewhere");
    assert!(
        matches!(open, ait_core::Outcome::Incomplete { .. }),
        "{open:?}"
    );
}

fn opened(root: &std::path::Path) -> crate::Code {
    crate::Code::open(&crate::Admission { workspace: root.to_path_buf(), sessions: crate::SessionPolicy::Call })
        .expect("the workspace opens")
}

/// Macros, switched-off code and a package that the workspace does not hold, with a trait and a
/// variant of the same name.
const HIDDEN: [(&str, &str); 5] = [
    (
        "src/lib.rs",
        "mod number;\npub mod value;\n#[cfg(fuzzing)]\npub mod fuzzing;\npub use number::Number;\n",
    ),
    (
        "src/number.rs",
        "pub struct Number(pub u64);\nmacro_rules! from { ($($ty:ty)*) => { $(impl From<$ty> for Number { fn from(n: $ty) -> Self { Number(n.into()) } })* } }\nfrom!(u8 u16);\n",
    ),
    (
        "src/value.rs",
        "use crate::number::Number;\npub enum Value { Number(Number) }\nmacro_rules! value { ($($ty:ty)*) => { $(impl From<$ty> for Value { fn from(n: $ty) -> Self { Value::Number(n.into()) } })* } }\nvalue!(u8);\n",
    ),
    (
        "src/fuzzing.rs",
        "use super::Number;\npub fn run(n: Number) -> Number { n }\n",
    ),
    (
        "fuzz/run.rs",
        "use carto_rust_fixture::value::Value;\nfn main() { let n = carto_rust_fixture::Number(1); let _ = Value::Number(n); }\n",
    ),
];

#[test]
fn a_rename_reaches_macros_switched_off_code_and_fuzz_targets_and_leaves_what_only_shares_the_name() {
    let root = rust_fixture();
    std::fs::create_dir_all(root.path().join("fuzz")).expect("a folder");
    for (file, text) in HIDDEN {
        std::fs::write(root.path().join(file), text).expect("a source");
    }
    let manifest =
        "[package]\nname = \"fuzz\"\nversion = \"0.0.0\"\n\n[dependencies]\ncarto-rust-fixture = { path = \"..\" }\n";
    std::fs::write(root.path().join("fuzz/Cargo.toml"), manifest).expect("a manifest");
    let code = opened(root.path());
    let request = serde_json::from_value(serde_json::json!({
        "target": { "kind": "symbol", "file": "src/number.rs", "name": ["Number"] }, "newName": "Amount", "apply": true,
    }))
    .expect("a rename");
    let outcome = code.change_rename(&request, || false);
    assert!(
        matches!(outcome, ait_core::Outcome::Answered { .. }),
        "{outcome:?}"
    );
    for (file, before) in HIDDEN {
        let kept = before
            .replace("Value::Number", "Value::Kept")
            .replace("{ Number(Number) }", "{ Kept(Number) }");
        let expected = kept.replace("Number", "Amount").replace("Kept", "Number");
        let after = std::fs::read_to_string(root.path().join(file)).expect("a source");
        assert_eq!(after, expected, "{file}");
    }
}

#[test]
fn a_rename_in_a_package_of_its_own_workspace_names_the_folder_to_ask_in() {
    let root = rust_fixture();
    let fuzz = root.path().join("fuzz");
    std::fs::create_dir_all(fuzz.join("src")).expect("nested source folder");
    std::fs::write(
        fuzz.join("Cargo.toml"),
        "[package]\nname = \"apart\"\nversion = \"0.2.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .expect("independent workspace");
    let lock = fuzz.join("Cargo.lock");
    let before = "version = 4\n\n[[package]]\nname = \"apart\"\nversion = \"0.1.0\"\n";
    std::fs::write(&lock, before).expect("stale lock");
    std::fs::write(
        fuzz.join("src/lib.rs"),
        "pub struct Word;\npub fn word() -> Word {\n    Word\n}\n",
    )
    .expect("source");
    let request = serde_json::from_value(serde_json::json!({
        "target": { "kind": "symbol", "file": "fuzz/src/lib.rs", "name": ["Word"] }, "newName": "Token", "apply": false,
    }))
    .expect("a rename");
    let outcome = opened(root.path()).change_rename(&request, || false);
    let ait_core::Outcome::Refused { refusal } = outcome else {
        panic!("the package has its own workspace: {outcome:?}");
    };
    assert!(
        refusal.to_string().contains("--workspace fuzz"),
        "{refusal}"
    );
    assert_eq!(
        std::fs::read_to_string(lock).expect("unchanged lock"),
        before
    );
}
