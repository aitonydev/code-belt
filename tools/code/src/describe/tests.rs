use super::missing_servers as missing;

#[test]
fn an_unselected_component_profile_is_not_a_missing_program() {
    let selected = super::profile_selection(
        crate::provider::svelte::LANGUAGE_SERVER,
        crate::provider::BundleSelection::Unselected { configuration: "CODE_BELT_SVELTE_SERVER_DIR" },
    );
    let value = serde_json::to_value(selected).expect("selection");
    assert_eq!(value["kind"], "unselected");
    assert_eq!(value["configuration"], "CODE_BELT_SVELTE_SERVER_DIR");
    assert!(
        value["setup"]
            .as_str()
            .expect("setup instruction")
            .contains("config/README.md")
    );
    assert!(value.get("availability").is_none());
}

#[test]
fn selected_component_profiles_preserve_verified_missing_and_invalid_states() {
    use crate::provider::BundleAvailability;
    for (availability, expected) in [
        (
            BundleAvailability::Available { version: "0.19.1".to_owned() },
            "available",
        ),
        (BundleAvailability::MissingBundle, "missing"),
        (
            BundleAvailability::Invalid { reason: "bundle digest differs".to_owned() },
            "unavailable",
        ),
    ] {
        let selected = super::profile_selection(
            crate::provider::svelte::LANGUAGE_SERVER,
            crate::provider::BundleSelection::Selected { availability },
        );
        let value = serde_json::to_value(selected).expect("selection");
        assert_eq!(value["kind"], "selected");
        assert_eq!(value["availability"]["kind"], expected);
    }
}

#[test]
fn a_selected_component_profile_names_the_missing_node_runtime() {
    let selected = super::profile_selection(
        crate::provider::svelte::LANGUAGE_SERVER,
        crate::provider::BundleSelection::Selected { availability: crate::provider::BundleAvailability::MissingNode },
    );
    let value = serde_json::to_value(selected).expect("selection");
    assert_eq!(value["kind"], "selected");
    assert_eq!(value["availability"]["kind"], "missing");
    assert_eq!(
        value["availability"]["program"],
        "the pinned Code Belt Node runtime"
    );
    assert!(
        value["availability"]["install"]
            .as_str()
            .unwrap()
            .contains("Code Belt Node runtime")
    );
}

#[test]
fn finding_a_place_checks_only_its_qualified_providers() {
    let asked = std::cell::RefCell::new(Vec::new());
    let lacking = super::lacking("find", |program| {
        asked.borrow_mut().push(program.to_owned());
        program == "tsrs"
    });
    assert_eq!(*asked.borrow(), ["tsrs", "rust-analyzer"]);
    assert_eq!(lacking.len(), 1);
    assert_eq!(
        lacking[0].what,
        "Rust requires the rust-analyzer Rust language server"
    );
}

#[test]
fn each_missing_server_is_missing_for_the_operations_that_ask_it_with_its_install_command() {
    let without = missing(|_| false);
    let keys: Vec<&str> = without.iter().map(|(key, _)| *key).collect();
    assert_eq!(
        keys,
        [
            "refs",
            "can-delete-many",
            "find",
            "show",
            "unused",
            "change-rename",
            "change-move",
            "change-apply",
            "change-recover",
            "change-replace",
            "change-batch",
            "change-rewrite",
            "change-rewrite-file",
            "change-list",
            "change-action",
            "change-imports",
            "change-delete",
            "uses",
            "match",
            "probe",
            "probe-runtime",
            "reach",
            "ask",
            "session-status",
            "session-stop",
            "setup"
        ]
    );
    let (_, refs) = &without[0];
    let what: Vec<(&str, &str)> = refs
        .iter()
        .map(|missing| (missing.what.as_str(), missing.get_it_with.as_str()))
        .collect();
    assert_eq!(
        what,
        [
            (
                "TypeScript requires the tsrs TypeScript language server",
                "npm install -g tsrs@7.1.0, then check it with `tsrs --version`"
            ),
            (
                "Rust requires the rust-analyzer Rust language server",
                "rustup component add rust-analyzer rust-src, then check it with `rust-analyzer --version`"
            ),
        ]
    );
}

/// Each operation lacks the servers that it asks, and no more. Find asks what refs asks, because its
/// place form asks the TypeScript server for a TypeScript file. Show asks rust-analyzer and the
/// schema servers for JSON and YAML files.
/// Unused and rename ask what refs asks, and recovery asks nothing.
#[test]
fn each_operation_lacks_the_servers_it_asks_and_no_more() {
    let without = missing(|_| false);
    let (_, refs) = &without[0];
    // Find asks the servers that refs asks; show may start the Rust or schema language server;
    // unused and rename ask the servers that refs asks.
    assert_eq!(without[1].1, *refs);
    assert_eq!(without[2].1, *refs);
    assert_eq!(
        without[3]
            .1
            .iter()
            .map(|missing| missing.what.as_str())
            .collect::<Vec<_>>(),
        [
            "Rust requires the rust-analyzer Rust language server",
            "JSON requires the pinned vscode-langservers-extracted JSON language server and Node runtime",
            "YAML requires the pinned YAML language server and Node runtime",
        ]
    );
    assert_eq!(without[4].1, *refs);
    assert_eq!(without[5].1[..2], *refs);
    assert_eq!(
        without[5].1[2].what,
        "Rust requires the cargo Rust compiler driver"
    );
    // Applying a move asks for the TypeScript provider, which also is the compiler that verifies it.
    assert_eq!(without[6].0, "change-move");
    let move_asks: Vec<&str> = without[6]
        .1
        .iter()
        .map(|missing| missing.what.as_str())
        .collect();
    assert_eq!(
        move_asks,
        ["TypeScript requires the tsrs TypeScript language server",]
    );
    // Recovery asks for nothing: it writes back what a receipt holds and runs no check.
    assert_eq!(without[8].0, "change-recover");
    assert_eq!(without[8].1, Vec::new());
    // A replacement asks for the compilers that verify its writes.
    assert_eq!(without[9].0, "change-replace");
    assert_eq!(
        without[9].1,
        [&without[5].1[..1], &without[5].1[2..]].concat()
    );
    // A rewrite that applies asks for the compilers that its apply runs, as a replacement does.
    assert_eq!(without[11].0, "change-rewrite");
    assert_eq!(without[11].1, without[9].1);
    assert_eq!(without[12].0, "change-rewrite-file");
    assert_eq!(without[12].1, without[9].1);
    assert_eq!(without[16].0, "change-delete");
    assert_eq!(without[16].1, without[5].1);
    // Uses asks the servers that refs asks, and so does can-delete-many.
    assert_eq!(without[17].1, *refs);
}

/// A batch asks what a delete asks, since it may delete.
#[test]
fn a_batch_asks_what_a_delete_asks() {
    let without = missing(|_| false);
    assert_eq!(without[10].0, "change-batch");
    assert_eq!(without[10].1, without[16].1);
}

/// Probe asks rust-analyzer alone; reach asks the cargo compiler driver alone.
#[test]
fn probe_and_reach_each_ask_one_server() {
    let without = super::inventory(|_| false);
    let probe = &without["probe"];
    assert_eq!(probe.len(), 1);
    assert_eq!(
        probe[0].what,
        "Rust requires the rust-analyzer Rust language server"
    );
    let reach = &without["reach"];
    assert_eq!(reach.len(), 1);
    assert_eq!(
        reach[0].what,
        "Rust requires the cargo Rust compiler driver"
    );
}

/// Reading retained debugger replies and managing sessions need no language server.
#[test]
fn offline_runtime_and_session_operations_ask_no_server() {
    let without = super::inventory(|_| false);
    for key in ["probe-runtime", "session-status", "session-stop"] {
        assert!(without[key].is_empty(), "{key}");
    }
}

#[test]
fn an_applied_plan_can_require_the_rename_providers_and_the_compilers() {
    let without = missing(|_| false);
    assert_eq!(without[7].0, "change-apply");
    let apply: Vec<&str> = without[7]
        .1
        .iter()
        .map(|missing| missing.what.as_str())
        .collect();
    assert_eq!(
        apply,
        [
            "TypeScript requires the tsrs TypeScript language server",
            "Rust requires the rust-analyzer Rust language server",
            "Rust requires the cargo Rust compiler driver",
        ]
    );
}

/// Every operation of the contract, and no other, says what it needs, so `describe` cannot
/// leave an operation out.
#[test]
fn each_operation_of_the_contract_says_what_it_needs() {
    let list: serde_json::Value = serde_json::from_str(code_contract::generated::operations()).expect("the list");
    let keys: Vec<&str> = list["operations"]
        .as_array()
        .expect("operations")
        .iter()
        .map(|operation| operation["key"].as_str().expect("a key"))
        .collect();
    let needs: Vec<&str> = missing(|_| true).iter().map(|(key, _)| *key).collect();
    assert_eq!(needs, keys);
}

const ASKED: &[&str] = &[
    "tsrs",
    "rust-analyzer",
    "tsrs",
    "rust-analyzer",
    "tsrs",
    "rust-analyzer",
    "rust-analyzer",
    "vscode-json-language-server",
    "yaml-language-server",
    "tsrs",
    "rust-analyzer",
    "tsrs",
    "rust-analyzer",
    "cargo",
    "tsrs",
    "tsrs",
    "rust-analyzer",
    "cargo",
    "tsrs",
    "cargo",
    "tsrs",
    "rust-analyzer",
    "cargo",
    "tsrs",
    "cargo",
    "tsrs",
    "cargo",
    "tsrs",
    "rust-analyzer",
    "tsrs",
    "rust-analyzer",
    "cargo",
    "tsrs",
    "rust-analyzer",
    "cargo",
    "tsrs",
    "rust-analyzer",
    "cargo",
    "tsrs",
    "rust-analyzer",
    "rust-analyzer",
    "cargo",
];

#[test]
fn installed_servers_leave_nothing_missing_and_the_lookup_is_asked_for_each() {
    let asked = std::cell::RefCell::new(Vec::new());
    let with = missing(|program| {
        asked.borrow_mut().push(program.to_owned());
        matches!(
            program,
            "tsrs" | "rust-analyzer" | "cargo" | "vscode-json-language-server" | "yaml-language-server"
        )
    });
    assert!(with.iter().all(|(_, lacking)| lacking.is_empty()));
    assert_eq!(*asked.borrow(), ASKED);
}

#[test]
fn a_missing_rust_analyzer_leaves_typescript_questions_their_server() {
    let with = missing(|program| program == "tsrs");
    let lacking: Vec<&str> = with[0]
        .1
        .iter()
        .map(|missing| missing.what.as_str())
        .collect();
    assert_eq!(
        lacking,
        ["Rust requires the rust-analyzer Rust language server"]
    );
}

#[test]
fn a_description_checks_each_prerequisite_once_and_the_next_description_checks_again() {
    use std::collections::BTreeSet;
    let mut seen = BTreeSet::new();
    let inventory = super::inventory(|program| {
        assert!(
            seen.insert(program.to_owned()),
            "duplicate probe for {program}"
        );
        program != "tsrs"
    });
    assert_eq!(seen.len(), ASKED.iter().collect::<BTreeSet<_>>().len());
    for (key, expected) in missing(|program| program != "tsrs") {
        assert_eq!(inventory.get(key), Some(&expected));
    }
    assert!(super::inventory(|_| true).values().all(Vec::is_empty));
}
