//! A test can reach a module without reaching every declaration it contains.

use serde_json::json;

use crate::asking::list;
use crate::graph::answer;
use crate::keys::workspace;

const PROBE: &[&str] = &["probe", "test-reach", "--scope", "src/domain.ts", "--json"];

#[test]
fn direct_test_evidence_and_an_indirect_file_path_do_not_look_the_same() {
    let root = workspace(
        &[
            (
                "src/domain.ts",
                "export const direct = 1;\nexport const indirect = 2;\nexport const unused = 3;\n",
            ),
            (
                "src/helper.ts",
                "import { indirect } from './domain';\nexport const helper = indirect;\n",
            ),
            (
                "src/use.test.ts",
                "import { direct } from './domain';\nimport { helper } from './helper';\nif (direct + helper !== 3) throw Error();\n",
            ),
        ],
        false,
    );
    let result = answer(root.path(), PROBE, 2);
    assert_eq!(result["value"]["examined"], json!(["src/domain.ts"]));
    let sites = list(&result["value"]["sites"]);
    assert_eq!(sites.len(), 1);
    assert_eq!(
        sites[0]["class"],
        json!({"kind":"unreached_by_tests","name":["unused"]})
    );
    assert_eq!(
        sites[0]["place"]["span"]["start"],
        json!({"line":3,"column":14})
    );
    assert_eq!(
        sites[0]["place"]["span"]["end"],
        json!({"line":3,"column":20})
    );
    let gaps = list(&result["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0]["kind"], "unclassified");
    assert_eq!(gaps[0]["file"], "src/domain.ts");
    assert_eq!(gaps[0]["at"], json!([{"line":2,"column":14}]));
}

#[test]
fn an_unresolved_test_import_cannot_prove_that_a_declaration_is_unreached() {
    let root = workspace(
        &[
            ("src/domain.ts", "export const unknown = 1;\n"),
            ("src/use.test.ts", "import './missing-module';\n"),
        ],
        false,
    );
    let result = answer(root.path(), PROBE, 2);
    assert_eq!(result["value"]["sites"], json!([]));
    assert!(list(&result["coverage"]["gaps"]).iter().any(|gap| {
        gap["kind"] == "source" && gap["gap"]["kind"] == "unresolved_import" && gap["gap"]["file"] == "src/use.test.ts"
    }));
}

#[test]
fn a_test_only_scope_needs_no_language_server_for_a_product_declaration() {
    let root = workspace(&[("src/use.test.ts", "export const fixture = 1;\n")], false);
    let output = crate::asking::command()
        .args([
            "probe",
            "test-reach",
            "--scope",
            "src/use.test.ts",
            "--sessions",
            "call",
            "--json",
        ])
        .current_dir(root.path())
        .env("PATH", "/nonexistent")
        .output()
        .expect("ask with no provider");
    assert!(output.status.success(), "{output:?}");
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).expect("answer");
    assert_eq!(result["kind"], "answered");
    assert_eq!(result["coverage"]["population"], 0);
    assert_eq!(result["value"]["examined"], json!([]));
    assert_eq!(result["value"]["sites"], json!([]));
}
