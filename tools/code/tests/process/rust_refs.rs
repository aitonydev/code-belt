//! Rust reference usage and its lexical holder, checked against the fixture's source.

use serde_json::json;

use crate::asking::list;
use crate::graph::answer;
use crate::keys::make_fixture;

#[test]
fn rust_refs_classifies_the_helper_call_and_names_its_caller() {
    let root = make_fixture("rust");
    let found = answer(
        root.path(),
        &["refs", "src/lib.rs#helper", "--usage", "call", "--json"],
        0,
    );
    let references = list(&found["value"]["references"]);
    assert_eq!(references.len(), 1, "{found}");
    let call = &references[0];
    assert_eq!(call["span"]["file"], "src/lib.rs");
    assert_eq!(call["span"]["start"], json!({"line": 8, "column": 5}));
    assert_eq!(call["usage"], "call");
    assert_eq!(call["holder"]["name"], json!(["total"]));
}

#[test]
fn a_filter_cannot_hide_an_external_use_from_a_deletion_expectation() {
    let root = make_fixture("rust");
    std::fs::write(
        root.path().join("src/lib.rs"),
        "fn recursive(n: u32) -> u32 { if n == 0 { n } else { recursive(n - 1) } }\n         pub fn callback() -> fn(u32) -> u32 { recursive }\n",
    )
    .expect("one self-call and one external value use");
    let target = "src/lib.rs#recursive";
    let filtered = answer(
        root.path(),
        &["refs", target, "--usage", "call", "--json"],
        0,
    );
    let calls = list(&filtered["value"]["references"]);
    assert_eq!(calls.len(), 1, "{filtered}");
    assert_eq!(calls[0]["holder"]["name"], json!(["recursive"]));
    let unfiltered = answer(root.path(), &["can-delete", target, "--json"], 1);
    let value_use = list(&unfiltered["value"]["references"])
        .iter()
        .find(|reference| reference["usage"] == "other" && reference["holder"]["name"] == json!(["callback"]))
        .expect("the external value use");
    let filtered_verdict = answer(
        root.path(),
        &[
            "refs", target, "--usage", "call", "--expect", "none", "--json",
        ],
        1,
    );
    assert_eq!(
        filtered_verdict["value"]["references"],
        filtered["value"]["references"]
    );
    assert_eq!(
        filtered_verdict["value"]["unfilteredDependency"], value_use["span"],
        "{filtered_verdict}"
    );
    let verdict = crate::asking::code(
        root.path(),
        &["refs", target, "--usage", "call", "--expect", "none"],
    );
    assert_eq!(verdict.status.code(), Some(1), "{verdict:?}");
    assert!(verdict.stdout.starts_with(b"no:"), "{verdict:?}");
}

/// `fuzz` keeps a Cargo workspace of its own, which the server of the root does not load.
fn with_a_nested_workspace() -> tempfile::TempDir {
    let root = make_fixture("rust");
    let package =
        |name: &str, more: &str| format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{more}");
    let locked = |name: &str, more: &str| format!("\n[[package]]\nname = \"{name}\"\nversion = \"0.1.0\"\n{more}");
    let write = |file: &str, text: String| std::fs::write(root.path().join(file), text).expect("a file of the fixture");
    std::fs::create_dir_all(root.path().join("fuzz/src")).expect("the nested workspace");
    write("Cargo.toml", package("checks", ""));
    write(
        "Cargo.lock",
        format!("version = 4\n{}", locked("checks", "")),
    );
    write("src/lib.rs", "pub fn parse() -> u8 { 1 }\n".to_owned());
    write(
        "fuzz/Cargo.toml",
        package(
            "fuzz",
            "[dependencies]\nchecks = { path = \"..\" }\n[workspace]\n",
        ),
    );
    write(
        "fuzz/Cargo.lock",
        format!(
            "version = 4\n{}{}",
            locked("checks", ""),
            locked("fuzz", "dependencies = [\n \"checks\",\n]\n")
        ),
    );
    write(
        "fuzz/src/main.rs",
        "struct Seed;\nfn main() { let _ = (checks::parse(), Seed); }\n".to_owned(),
    );
    root
}

#[test]
fn a_nested_cargo_workspace_is_read_for_the_places_it_holds() {
    let root = with_a_nested_workspace();
    for (target, use_in, column) in [
        ("src/lib.rs#parse", "fuzz/src/main.rs", 30),
        ("fuzz/src/main.rs#Seed", "fuzz/src/main.rs", 39),
    ] {
        let found = answer(root.path(), &["refs", target, "--json"], 0);
        let references = list(&found["value"]["references"]);
        assert_eq!(references.len(), 1, "{target}: {found}");
        assert_eq!(references[0]["span"]["file"], use_in, "{found}");
        assert_eq!(
            references[0]["span"]["start"],
            json!({"line": 2, "column": column}),
            "{found}"
        );
    }
}

#[test]
fn a_nested_lock_that_fell_behind_is_brought_up_to_date_outside_the_project() {
    let root = with_a_nested_workspace();
    let lock = root.path().join("fuzz/Cargo.lock");
    let behind = std::fs::read_to_string(&lock)
        .expect("the lock")
        .replacen("0.1.0", "0.0.9", 1);
    std::fs::write(&lock, &behind).expect("a lock of an earlier version");
    let found = answer(root.path(), &["refs", "src/lib.rs#parse", "--json"], 0);
    assert_eq!(list(&found["value"]["references"]).len(), 1, "{found}");
    assert_eq!(
        std::fs::read_to_string(&lock).expect("the lock after"),
        behind
    );
}

#[test]
fn a_nested_cargo_workspace_that_cargo_cannot_resolve_is_named_with_the_reason() {
    let root = with_a_nested_workspace();
    let manifest = root.path().join("fuzz/Cargo.toml");
    let text = std::fs::read_to_string(&manifest).expect("the manifest");
    let text = text.replace(
        "[workspace]",
        "no-such-package-anywhere = \"1\"\n[workspace]",
    );
    std::fs::write(&manifest, text).expect("a dependency that is not downloaded");
    let found = answer(root.path(), &["refs", "src/lib.rs#parse", "--json"], 2);
    let gaps = list(&found["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{found}");
    assert_eq!(gaps[0]["file"], "fuzz/src/main.rs", "{found}");
    assert!(
        gaps[0]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("the Cargo workspace in fuzz") && reason.contains("no-such-package-anywhere")),
        "{found}"
    );
}

fn allocator_fixture() -> tempfile::TempDir {
    let root = make_fixture("rust");
    std::fs::write(root.path().join("src/lib.rs"), "#[global_allocator]\nstatic MANAGED: std::alloc::System = std::alloc::System;\nstatic UNUSED_SIBLING: u8 = 0;\n#[cfg_attr(any(), global_allocator)]\nstatic CONDITIONAL: std::alloc::System = std::alloc::System;\n#[doc = \"global_allocator\"]\nstatic LOOKALIKE: u8 = 0;\nmod scope { static MANAGED: u8 = 0; }\n").expect("allocator source");
    root
}

fn assert_complete_absence(root: &std::path::Path, names: &[&str]) {
    for name in names {
        let target = format!("src/lib.rs#{name}");
        let found = answer(root, &["can-delete", &target, "--json"], 0);
        assert_eq!(found["value"]["references"], json!([]), "{found}");
        assert_eq!(found["value"]["implementations"], json!([]), "{found}");
        assert!(
            found["value"].get("compilerRegistrations").is_none(),
            "{found}"
        );
    }
}

#[test]
fn allocator_registration_keeps_references_and_deletion_from_claiming_absence() {
    let root = allocator_fixture();
    for operation in ["refs", "can-delete"] {
        let found = answer(
            root.path(),
            &[operation, "src/lib.rs#MANAGED", "--line", "2", "--json"],
            2,
        );
        let gaps = list(&found["coverage"]["gaps"]);
        let registrations = list(&found["value"]["compilerRegistrations"]);
        assert_eq!(registrations.len(), 1, "{found}");
        assert_eq!(registrations[0]["kind"], "global_allocator");
        assert_eq!(registrations[0]["conditional"], false);
        assert_eq!(
            registrations[0]["declaration"]["start"],
            json!({"line":2,"column":8})
        );
        assert_eq!(
            registrations[0]["attribute"]["start"],
            json!({"line":1,"column":1})
        );
        assert_eq!(
            registrations[0]["origin"]["program"]["name"],
            "ra_ap_syntax"
        );
        assert!(
            gaps.iter().any(|gap| gap["file"] == "src/lib.rs"
                && gap["at"][0]["line"] == 1
                && gap["reason"]
                    .as_str()
                    .is_some_and(|reason| reason.contains("global_allocator"))),
            "{found}"
        );
    }
    assert_complete_absence(
        root.path(),
        &["UNUSED_SIBLING", "LOOKALIKE", "scope.MANAGED"],
    );
    let unused = answer(root.path(), &["unused", "src/lib.rs", "--json"], 2);
    assert_eq!(
        list(&unused["value"]["compilerRegistrations"]).len(),
        2,
        "{unused}"
    );
    assert!(
        list(&unused["value"]["unused"]).iter().all(|entry| {
            entry["declaration"]["span"]["start"]["line"] != 2 && entry["declaration"]["span"]["start"]["line"] != 5
        }),
        "registered declarations must stay undecided: {unused}"
    );
    let names = crate::unused::listed_unused(&unused);
    assert!(names.contains("src/lib.rs#UNUSED_SIBLING"), "{unused}");
    assert!(
        names.contains("src/lib.rs#MANAGED"),
        "the separate nested static is unused: {unused}"
    );
}

#[test]
fn conditional_allocator_registration_is_not_treated_as_inactive_from_syntax() {
    let root = allocator_fixture();
    let found = answer(
        root.path(),
        &["can-delete", "src/lib.rs#CONDITIONAL", "--json"],
        2,
    );
    assert_eq!(
        found["value"]["compilerRegistrations"][0]["conditional"], true,
        "{found}"
    );
    assert!(
        list(&found["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["file"] == "src/lib.rs"
                && gap["at"][0]["line"] == 4
                && gap["reason"]
                    .as_str()
                    .is_some_and(|reason| reason.contains("cfg"))),
        "{found}"
    );
}

#[test]
fn opaque_cfg_metadata_keeps_only_its_own_static_undecided_without_inventing_a_registration() {
    for attribute in [
        "#[r#cfg_attr(all(), global_allocator)]",
        "#[cfg_attr(all(), r#cfg_attr(all(), global_allocator))]",
    ] {
        let root = allocator_fixture();
        let path = root.path().join("src/lib.rs");
        let source = std::fs::read_to_string(&path).expect("fixture source");
        std::fs::write(&path, source.replacen("#[global_allocator]", attribute, 1)).expect("raw cfg source");
        let found = answer(
            root.path(),
            &["can-delete", "src/lib.rs#MANAGED", "--line", "2", "--json"],
            2,
        );
        assert!(
            found["value"].get("compilerRegistrations").is_none(),
            "{found}"
        );
        assert!(
            list(&found["coverage"]["gaps"]).iter().any(|gap| {
                gap["file"] == "src/lib.rs"
                    && gap["at"][0]["line"] == 1
                    && gap["reason"]
                        .as_str()
                        .is_some_and(|reason| reason.contains("opaque cfg"))
            }),
            "{found}"
        );
        assert_complete_absence(root.path(), &["UNUSED_SIBLING"]);
    }
}

#[test]
fn rust_test_markers_prevent_absence_without_claiming_harness_binding_or_activation() {
    let root = make_fixture("rust");
    std::fs::write(root.path().join("src/lib.rs"), "#[test]\nfn registered_test() {}\nfn unused_sibling() {}\n#[cfg_attr(any(), test)]\nfn conditional_test() {}\n#[doc = \"test\"]\nfn lookalike() {}\n").expect("test registration fixture");
    for (name, line) in [("registered_test", 1), ("conditional_test", 4)] {
        let target = format!("src/lib.rs#{name}");
        let found = answer(root.path(), &["can-delete", &target, "--json"], 2);
        assert!(
            found["value"].get("compilerRegistrations").is_none(),
            "{found}"
        );
        assert!(
            list(&found["coverage"]["gaps"]).iter().any(|gap| {
                gap["at"][0]["line"] == line
                    && gap["reason"]
                        .as_str()
                        .is_some_and(|reason| reason.contains("test-like attribute"))
            }),
            "{found}"
        );
    }
    assert_complete_absence(root.path(), &["unused_sibling", "lookalike"]);
    let unused = answer(root.path(), &["unused", "src/lib.rs", "--json"], 2);
    assert_eq!(
        crate::unused::listed_unused(&unused)
            .into_iter()
            .collect::<Vec<_>>(),
        ["src/lib.rs#lookalike", "src/lib.rs#unused_sibling"],
        "{unused}"
    );
}

#[test]
fn a_declaration_that_a_cfg_leaves_out_says_that_and_not_that_the_evidence_disagrees() {
    let root = make_fixture("rust");
    let source = "fn twin() -> u8 {\n    1\n}\n#[cfg(any())]\nfn twin() -> u8 {\n    2\n}\n#[cfg(any())]\nfn lonely() -> u8 {\n    twin()\n}\npub fn total() -> u8 {\n    twin()\n}\n";
    std::fs::write(root.path().join("src/lib.rs"), source).expect("cfg source");
    let unused = answer(root.path(), &["unused", "src/lib.rs", "--json"], 2);
    let undecided: Vec<_> = list(&unused["value"]["undecided"])
        .iter()
        .map(|entry| entry["declaration"]["span"]["start"]["line"].clone())
        .collect();
    assert_eq!(undecided, [json!(5), json!(9)], "{unused}");
    let gaps = list(&unused["coverage"]["gaps"]);
    for line in [5, 9] {
        assert!(
            gaps.iter().any(|gap| {
                list(&gap["at"]).iter().any(|at| at["line"] == line)
                    && gap["reason"]
                        .as_str()
                        .is_some_and(|reason| reason.contains("`#[cfg]` leaves"))
            }),
            "{unused}"
        );
    }
    assert!(
        gaps.iter().all(|gap| gap["kind"] != "methods_disagree"),
        "{unused}"
    );
}

#[test]
fn a_name_that_a_macro_call_declares_is_found_and_is_never_free() {
    let root = make_fixture("rust");
    let source = "macro_rules! actions {\n    ($($name:ident),*) => {\n        $(pub struct $name;)*\n    };\n}\nactions!(Tab, TabPrev);\npub fn pressed() -> Tab {\n    Tab\n}\n";
    std::fs::write(root.path().join("src/lib.rs"), source).expect("macro source");
    let found = answer(
        root.path(),
        &["can-delete", "src/lib.rs#TabPrev", "--json"],
        2,
    );
    assert_eq!(
        found["value"]["symbol"]["declarations"][0]["span"]["start"]["line"], 6,
        "{found}"
    );
    let gaps = list(&found["coverage"]["gaps"]);
    assert!(
        gaps.iter().any(|gap| gap["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("a macro makes it"))),
        "{found}"
    );
    let missing = answer(
        root.path(),
        &["can-delete", "src/lib.rs#Missing", "--json"],
        3,
    );
    assert_eq!(missing["refusal"]["kind"], "symbol_not_found", "{missing}");
}

#[test]
fn a_name_that_the_rust_file_does_not_spell_is_not_found_with_no_server_to_ask() {
    let root = make_fixture("rust");
    let source = "macro_rules! actions { ($name:ident) => { pub struct $name; }; }\nactions!(Tab);\n";
    std::fs::write(root.path().join("src/lib.rs"), source).expect("macro source");
    let empty = tempfile::tempdir().expect("a folder with no programs");
    let ends = |target: &str| {
        let asked = crate::asking::command()
            .args(["refs", target, "--json"])
            .current_dir(root.path())
            .env("PATH", empty.path())
            .env("XDG_DATA_HOME", empty.path())
            .output()
            .expect("run code");
        asked.status.code()
    };
    assert_eq!(ends("src/lib.rs#Tob"), Some(3), "refused at once");
    assert_eq!(ends("src/lib.rs#Tab"), Some(4), "only a server can say");
}

#[test]
fn rust_callers_include_renamed_imports_but_exclude_local_lookalikes() {
    let root = make_fixture("rust");
    let source = r"pub fn score() -> i32 { 42 }
use crate::score as rate;
pub fn first() -> i32 { rate() + rate() }
pub fn other() -> i32 {
    fn rate() -> i32 { 7 }
    rate()
}
mod nested {
    use crate::{score as points};
    pub fn second() -> i32 { points() }
}
pub fn direct() -> i32 { score() }
";
    std::fs::write(root.path().join("src/lib.rs"), source).expect("Rust alias fixture");
    let result = answer(
        root.path(),
        &["refs", "src/lib.rs#score", "--usage", "call", "--json"],
        0,
    );
    let calls: Vec<_> = list(&result["value"]["references"])
        .iter()
        .map(|r| json!([r["span"]["start"]["line"], r["alias"]]))
        .collect();
    assert_eq!(
        json!(calls),
        json!([[3, "rate"], [3, "rate"], [10, "points"], [12, null]])
    );
}

#[test]
fn rust_aliases_respect_blocks_reexports_and_unrelated_inactive_modules() {
    let root = make_fixture("rust");
    let write = |name: &str, text: &str| std::fs::write(root.path().join("src").join(name), text).expect("module");
    write(
        "lib.rs",
        r"pub fn score() -> i32 { 42 }
mod facade;
mod caller;
#[cfg(any())] mod unrelated;
pub fn direct() -> i32 { score() }
",
    );
    write("facade.rs", "pub use crate::score as f;\n");
    write(
        "caller.rs",
        r"pub fn caller() -> i32 {
    use crate::facade::f as g;
    g() + crate::facade::f()
}
",
    );
    write(
        "unrelated.rs",
        r"fn f() -> i32 { 1 }
fn g() -> i32 { 2 }
pub fn other() -> i32 { f() + g() }
",
    );
    assert_alias_calls(
        root.path(),
        [("src/caller.rs", "f"), ("src/caller.rs", "g")],
    );
}

#[test]
fn aliases_introduced_by_a_macro_and_a_compiled_ignored_module_have_callers() {
    let root = make_fixture("rust");
    let write = |name: &str, text: &str| std::fs::write(root.path().join(name), text).expect("write fixture");
    write(
        "src/lib.rs",
        r#"pub fn score() -> i32 { 42 }
macro_rules! generated { () => { use crate::score as f; } }
generated!();
#[path = "generated.rs"] mod caller;
pub fn run() -> i32 { f() + crate::score() }
"#,
    );
    write(".gitignore", "/src/generated.rs\n");
    write(
        "src/generated.rs",
        "use crate::score as alias;\npub fn test() -> i32 { alias() }\n",
    );
    assert_alias_calls(
        root.path(),
        [("src/lib.rs", "f"), ("src/generated.rs", "alias")],
    );
}

fn assert_alias_calls(root: &std::path::Path, expected: [(&str, &str); 2]) {
    let result = answer(
        root,
        &["refs", "src/lib.rs#score", "--usage", "call", "--json"],
        0,
    );
    let calls = list(&result["value"]["references"]);
    assert_eq!(calls.len(), 3, "{result}");
    for (file, alias) in expected {
        assert!(
            calls
                .iter()
                .any(|site| site["span"]["file"] == file && site["alias"] == alias),
            "{result}"
        );
    }
}
