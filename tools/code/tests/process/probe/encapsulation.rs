//! Export sites, their workspace consumers, and the outcome without the real provider.

use serde_json::Value;

use super::assert_sites_and_population;
use crate::asking::list;
use crate::graph::answer;
use crate::keys::make_fixture;

const PROBE: &[&str] = &["probe", "encapsulation", "--scope", "src", "--json"];

#[test]
fn exported_names_and_their_live_consumers_match_the_hand_written_key() {
    let root = make_fixture("probes/encapsulation");
    let key: Value =
        serde_json::from_str(include_str!("../../fixtures/probes/encapsulation/key.json")).expect("the encapsulation key");
    let found = answer(root.path(), PROBE, 0);
    assert_sites_and_population(&found, &key);
    assert_eq!(found["value"]["limits"], key["limits"]);
    let sites = list(&found["value"]["sites"]);
    let expected = list(&key["sites"]);
    for (site, entry) in sites.iter().zip(expected) {
        assert_eq!(site["class"]["consumers"], entry["consumers"], "{site}");
        assert_eq!(site["origin"]["program"]["name"], "tsrs", "{site}");
    }
}

#[test]
fn an_unavailable_provider_keeps_the_export_sites_and_leaves_consumers_unknown() {
    let root = make_fixture("probes/encapsulation");
    let output = crate::asking::command()
        .args(PROBE)
        .current_dir(root.path())
        .env("PATH", "/nonexistent")
        .output()
        .expect("run the probe with no provider");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let found: Value = serde_json::from_slice(&output.stdout).expect("the partial answer");
    assert_eq!(found["kind"], "incomplete");
    let sites = list(&found["value"]["sites"]);
    assert_eq!(sites.len(), 3);
    assert!(
        sites
            .iter()
            .all(|site| site["class"].get("consumers").is_none())
    );
    assert_eq!(found["coverage"]["gaps"][0]["kind"], "consumers_not_read");
}

#[test]
fn conditional_commonjs_exports_are_candidates_and_local_rebindings_are_not() {
    let root = crate::keys::workspace(
        &[(
            "src/api.js",
            r"function implementation() {}
module.exports = { publicName: implementation, implementation };
if (enabled) module.exports.publicName = implementation;
function local(exports) { exports.privateName = implementation; }
function rebound() { let exports = {}; exports = { localName: implementation }; }
function hidden(module) { module.exports = { implementation }; }
",
        )],
        false,
    );
    let found = answer(
        root.path(),
        &["probe", "encapsulation", "--scope", "src/api.js", "--json"],
        2,
    );
    let lines: Vec<_> = list(&found["value"]["sites"])
        .iter()
        .map(|site| {
            site["place"]["span"]["start"]["line"]
                .as_u64()
                .expect("line")
        })
        .collect();
    assert_eq!(lines, [2, 2, 3], "{found}");
    assert!(
        list(&found["coverage"]["gaps"])
            .iter()
            .any(|gap| gap["kind"] == "unclassified"),
        "{found}"
    );
}

#[test]
fn dynamic_commonjs_writes_keep_a_gap_even_without_a_static_export() {
    let root = crate::keys::workspace(
        &[(
            "api.js",
            "module.exports = { ...other };\nmodule.exports[method] = run;\n",
        )],
        false,
    );
    let found = answer(
        root.path(),
        &["probe", "encapsulation", "--scope", "api.js", "--json"],
        2,
    );
    assert!(list(&found["value"]["sites"]).is_empty(), "{found}");
    let gaps = list(&found["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 2, "{found}");
    assert_eq!(gaps[0]["at"][0]["line"], 1);
    assert_eq!(gaps[1]["at"][0]["line"], 2);
}
