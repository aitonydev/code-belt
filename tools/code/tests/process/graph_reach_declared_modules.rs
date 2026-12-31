//! A macro that expands to nothing but `mod name;` items, as `automod::dir!` does, declares those
//! modules: direct reach reads them as written modules and closes over them.

use crate::asking::list;
use crate::graph::answer;
use crate::keys::workspace;

const MANIFEST: &str = "[package]\nname = \"declared-modules\"\nversion = \"0.0.0\"\nedition = \"2021\"\n";

fn crate_with(expansion: &str) -> tempfile::TempDir {
    let library = format!(
        "macro_rules! modules {{ ($($name:ident),*) => {{ {expansion} }}; }}\nmodules!(user);\npub fn helper() -> u32 {{ 1 }}\n"
    );
    workspace(
        &[
            ("Cargo.toml", MANIFEST),
            ("src/lib.rs", &library),
            (
                "src/user.rs",
                "pub fn agent() -> u32 {\n    crate::helper()\n}\n",
            ),
        ],
        false,
    )
}

const QUESTION: [&str; 6] = [
    "reach",
    "--symbol",
    "src/lib.rs#helper",
    "--depth",
    "direct",
    "--json",
];

#[test]
fn modules_a_macro_declares_are_read_and_close_direct_reach() {
    let root = crate_with("$(pub mod $name;)*");
    let found = answer(root.path(), &QUESTION, 0);
    assert!(
        list(&found["value"]["reached"])
            .iter()
            .any(|entry| entry["via"]["at"]["file"] == "src/user.rs"),
        "{found}"
    );
}

#[test]
fn an_expansion_that_adds_more_than_module_declarations_stays_open() {
    let root = crate_with("$(pub mod $name;)* pub fn generated() {}");
    let found = answer(root.path(), &QUESTION, 2);
    assert!(
        list(&found["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["file"] == "src/lib.rs"
                && gap["reason"]
                    .as_str()
                    .is_some_and(|reason| reason.contains("module expansion"))),
        "{found}"
    );
}
