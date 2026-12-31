use super::super::make_fixture;
use super::support::describe_without_programs;
use crate::asking::binary;
use crate::pinned::pinned_fallow;
use ait_test::assert_describes;
use serde_json::{Value, json};
use std::path::Path;

#[test]
fn optional_profiles_are_unselected_without_their_configuration() {
    let empty = tempfile::tempdir().expect("no optional programs");
    let value: Value = serde_json::from_str(&describe_without_programs(empty.path(), &["--json"])).expect("JSON");
    let profiles = crate::asking::list(&value["evidence"]["profiles"]);
    let names: Vec<_> = profiles
        .iter()
        .map(|profile| crate::asking::text(&profile["profile"]))
        .collect();
    assert_eq!(
        names,
        [
            "angular_templates",
            "svelte_script_definitions",
            "vue_script_definitions",
            "component_renames"
        ]
    );
    for profile in profiles {
        assert_eq!(profile["selection"]["kind"], "unselected");
        assert!(profile["selection"].get("availability").is_none());
    }
    let text = describe_without_programs(empty.path(), &[]);
    assert!(text.contains("Svelte script definitions · unselected (CODE_BELT_SVELTE_SERVER_DIR)"));
    assert!(text.contains("Angular templates · unselected (CODE_BELT_ANGULAR_SERVER_DIR)"));
    assert!(text.contains("JS/TS extractions and Vue, Astro and MDX renames · unselected (CODE_BELT_COMPONENTS_DIR)"));
}

#[test]
fn a_selected_relative_bundle_is_invalid_rather_than_unselected() {
    let empty = tempfile::tempdir().expect("no optional programs");
    let output = crate::asking::command()
        .args(["describe", "--json"])
        .env("PATH", empty.path())
        .env("XDG_DATA_HOME", empty.path())
        .env("CODE_BELT_SVELTE_SERVER_DIR", "relative-bundle")
        .env_remove("CODE_BELT_VUE_SERVER_DIR")
        .env_remove("CODE_BELT_ANGULAR_SERVER_DIR")
        .env_remove("CODE_BELT_COMPONENTS_DIR")
        .output()
        .expect("inspect selected profile");
    assert!(output.status.success(), "{output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    let svelte = crate::asking::list(&value["evidence"]["profiles"])
        .iter()
        .find(|profile| profile["profile"] == "svelte_script_definitions")
        .expect("the Svelte profile");
    let selection = &svelte["selection"];
    assert_eq!(selection["kind"], "selected");
    assert_eq!(selection["availability"]["kind"], "unavailable");
    assert!(
        selection["availability"]["reason"]
            .as_str()
            .expect("reason")
            .contains("absolute path")
    );
}

#[test]
fn describe_holds_the_committed_operation_list_and_the_version_names_the_commit() {
    assert_describes(
        binary(),
        include_str!("../../../contract/generated/operations.json"),
    );
    ait_test::assert_version_names_its_commit(binary(), Path::new("."));
}

#[test]
fn describe_reports_available_missing_and_unsupported_evidence() {
    let empty = tempfile::tempdir().expect("a directory with no programs");
    let describe = |args: &[&str]| describe_without_programs(empty.path(), args);
    let value: Value = serde_json::from_str(&describe(&["--json"])).expect("JSON");
    let rows = crate::asking::list(&value["evidence"]["matrix"]);
    let languages: Vec<_> = rows
        .iter()
        .map(|row| crate::asking::text(&row["language"]))
        .collect();
    let expected: Vec<_> = "typescript javascript rust python go java ruby bash html css sql json yaml markdown"
        .split_ascii_whitespace()
        .collect();
    assert_eq!(languages, expected);
    let keys: Vec<_> = "syntax exact_syntax language_provider convention_source module_graph structural_matcher index"
        .split_ascii_whitespace()
        .collect();
    for row in rows {
        let sources = crate::asking::list(&row["sources"]);
        let names: Vec<_> = sources
            .iter()
            .map(|cell| crate::asking::text(&cell["source"]))
            .collect();
        assert_eq!(names, keys, "{row}");
    }
    assert_eq!(
        rows[0]["sources"][1]["status"],
        json!({
            "kind":"available","program":{"name":"oxc","version":"0.165.1"}
        })
    );
    assert_eq!(
        rows[0]["sources"][2]["status"],
        json!({
            "kind":"missing","program":"tsrs",
            "install":"npm install -g tsrs@7.1.0, then check it with `tsrs --version`"
        })
    );
    for (row, grammar, version) in [
        (&rows[3], "tree-sitter-python", "0.25.0"),
        (&rows[7], "tree-sitter-bash", "0.25.1"),
    ] {
        assert_eq!(
            row["sources"][0]["status"],
            json!({"kind":"available","program":{"name":grammar,"version":version}})
        );
    }
    let python = &rows[3]["sources"][2]["status"];
    assert_eq!(python["kind"], "missing");
    assert_eq!(python["program"], "basedpyright");
    assert_eq!(
        rows[7]["sources"][2]["status"],
        json!({"kind":"unsupported"})
    );
    let text = describe(&[]);
    assert!(text.contains("TypeScript · syntax = unsupported · exact syntax = oxc 0.165.1"));
    assert!(text.contains("language provider = tsrs is missing. To get it: npm install"));
}

#[test]
fn describe_names_the_module_graph_matcher_index_and_missing_convention_source() {
    let empty = tempfile::tempdir().expect("a directory with no programs");
    let found: Value = serde_json::from_str(&describe_without_programs(empty.path(), &["--json"])).expect("JSON");
    let rows = crate::asking::list(&found["evidence"]["matrix"]);
    assert_eq!(
        rows[0]["sources"][3]["status"],
        json!({"kind":"missing","program":pinned_fallow(),"install":"`./code-belt-setup fallow` in the folder of the binary release, or in the Code Belt source `cargo run --locked -p ait-release --example code-belt-setup -- fallow`"})
    );
    assert_eq!(rows[2]["sources"][4]["status"]["program"], "cargo");
    assert_eq!(rows[2]["sources"][4]["status"]["kind"], "missing");
    for (row, source, name, version) in [
        (1, 4, "oxc_resolver", "11.25.1"),
        (3, 5, "ast-grep-core", "0.51.4"),
        (10, 6, "SQLite", rusqlite::version()),
    ] {
        assert_eq!(
            rows[row]["sources"][source]["status"],
            json!({"kind":"available","program":{"name":name,"version":version}})
        );
    }
}

/// A description looks for a program and does not run it: each program on this search path leaves a
/// file when it starts.
#[test]
fn describe_and_setup_find_the_language_servers_without_starting_one() {
    use std::os::unix::fs::PermissionsExt;
    let root = make_fixture("typescript");
    let programs = tempfile::tempdir().expect("a folder of programs");
    let started = programs.path().join("started");
    for name in [
        "tsrs",
        "rust-analyzer",
        "cargo",
        "gopls",
        "jdtls",
        "ruby-lsp",
        "ruff",
        "node",
    ] {
        let program = programs.path().join(name);
        std::fs::write(
            &program,
            format!("#!/bin/sh\necho {name} >> '{}'\n", started.display()),
        )
        .expect("a program");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("an executable program");
    }
    let ask = |operation: &str| {
        let output = crate::asking::command()
            .args([operation, "--json"])
            .current_dir(root.path())
            .env("PATH", programs.path())
            .output()
            .expect("run code-belt");
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<Value>(&output.stdout).expect("JSON")
    };
    let found = json!({"kind":"available","program":{"name":"tsrs","version":"unknown"}});
    assert_eq!(
        ask("describe")["evidence"]["matrix"][0]["sources"][2]["status"],
        found
    );
    assert_eq!(ask("setup")["value"]["languages"][0]["server"], found);
    assert!(!started.exists(), "{:?}", std::fs::read_to_string(&started));
}

#[test]
fn describe_names_the_grammar_and_the_missing_server_of_go_java_and_ruby() {
    let empty = tempfile::tempdir().expect("a directory with no programs");
    let value: Value = serde_json::from_str(&describe_without_programs(empty.path(), &["--json"])).expect("JSON");
    let rows = crate::asking::list(&value["evidence"]["matrix"]);
    for (row, grammar, version, server) in [
        (&rows[4], "tree-sitter-go", "0.25.0", "gopls"),
        (&rows[5], "tree-sitter-java", "0.23.5", "jdtls"),
        (&rows[6], "tree-sitter-ruby", "0.23.1", "ruby-lsp"),
    ] {
        assert_eq!(
            row["sources"][0]["status"],
            json!({"kind":"available","program":{"name":grammar,"version":version}})
        );
        assert_eq!(row["sources"][2]["status"]["kind"], "missing", "{row}");
        assert_eq!(row["sources"][2]["status"]["program"], server, "{row}");
    }
}
