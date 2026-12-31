//! Process-tier controls for the qualified Specta exporter repairs.
use std::{fs, path::PathBuf, process::Command};

use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::{Type, Types};

#[path = "process/protocol.rs"]
mod protocol;

#[path = "process/vendor.rs"]
mod vendor;
#[path = "process/wire.rs"]
mod wire;

#[test]
fn pinned_effect_exporter_sources_and_flatten_patch_match_the_admitted_digests() {
    let folder = workspace_root().unwrap().join("vendor/specta-effect");
    let manifest: serde_json::Value = serde_json::from_slice(&fs::read(folder.join("upstream.json")).unwrap()).unwrap();
    assert_eq!(manifest["crate"], "specta-effect");
    assert_eq!(manifest["version"], "0.0.1");
    assert_eq!(manifest["license"], "MIT");
    assert_eq!(
        manifest["revision"],
        "cb67fe3b2b7ad19b977169ac6c253c1cac93272d"
    );
    assert_eq!(
        manifest["archiveSha256"],
        "370ea535e62abb395eb3fdf81d1345eb98bb7aca01d1f2dceeb3a8d00d54e7a7"
    );
    assert_eq!(
        manifest["patchSha256"],
        "bd662aa0050ca42f34e6e4159a9b7e708f4f381a7650794afa3f8dc2070e71a9"
    );
    assert_eq!(
        manifest["licenseSha256"],
        "9ec86f39e235fcd35e6d91ef3fd4d6b88e5763f3ce1e296c222969986b6f6475"
    );
    assert!(
        manifest["retirementCondition"]
            .as_str()
            .is_some_and(|condition| condition.contains("real Transcript Message/Speaker Effect decode checks"))
    );
    vendor::verify(&folder).unwrap();
}

#[derive(Type, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Position {
    line: u32,
    column: u32,
}

#[derive(Type, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Probe {
    Item {
        #[serde(flatten)]
        at: Position,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Cancelled {},
}

#[test]
fn generated_schemas_keep_strict_optional_and_flattened_serde_admission() {
    let types = Types::default().register::<Probe>();
    let generated = specta_effect::Effect::default()
        .export(&types, specta_serde::Format)
        .unwrap();
    let declarations = specta_typescript::Typescript::default()
        .export(&types, specta_serde::Format)
        .unwrap();
    let schema = specta_jsonschema::JsonSchema::default()
        .export_value(&types, specta_serde::Format)
        .unwrap();
    assert_eq!(schema["$defs"]["Position"]["additionalProperties"], false);
    let cases = [
        json!({"kind":"item", "line":1, "column":2}),
        json!({"kind":"item", "line":1, "column":2, "label":"here"}),
        json!({"kind":"item", "line":1, "column":2, "label":null}),
        json!({"kind":"item", "line":1, "column":2, "extra":true}),
        json!({"kind":"item", "line":1}),
        json!({"kind":"cancelled"}),
        json!({"kind":"cancelled", "extra":true}),
    ];
    let expected: Vec<bool> = cases
        .iter()
        .map(|case| serde_json::from_value::<Probe>(case.clone()).is_ok())
        .collect();
    // Independent Serde outcomes, so losing strictness cannot make the test agree with itself.
    assert_eq!(expected, [true, true, true, false, false, true, false]);
    check_typescript(&generated, &declarations, &json!([cases, expected])).unwrap();
}

fn check_typescript(schemas: &str, declarations: &str, cases: &serde_json::Value) -> Result<(), Box<dyn std::error::Error>> {
    let root = workspace_root()?;
    fs::create_dir_all(root.join("target"))?;
    let folder = tempfile::tempdir_in(root.join("target"))?;
    fs::write(folder.path().join("schemas.ts"), schemas)?;
    fs::write(folder.path().join("types.ts"), declarations)?;
    fs::write(folder.path().join("cases.json"), cases.to_string())?;
    fs::write(folder.path().join("check.ts"), CHECK)?;
    for (program, arguments) in [
        (
            root.join("node_modules/.bin/tsc"),
            vec![
                "--noEmit",
                "--strict",
                "--exactOptionalPropertyTypes",
                "--noUncheckedIndexedAccess",
                "--skipLibCheck",
                "--types",
                "bun",
                "--target",
                "esnext",
                "--module",
                "esnext",
                "--moduleResolution",
                "bundler",
                "--allowImportingTsExtensions",
                "check.ts",
            ],
        ),
        (PathBuf::from("bun"), vec!["run", "check.ts"]),
    ] {
        let ran = Command::new(program)
            .current_dir(folder.path())
            .args(arguments)
            .output()?;
        assert!(
            ran.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&ran.stdout),
            String::from_utf8_lossy(&ran.stderr)
        );
    }
    Ok(())
}

fn workspace_root() -> Result<PathBuf, Box<dyn std::error::Error>> {
    Ok(
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").ok_or("no manifest folder")?)
            .ancestors()
            .nth(2)
            .ok_or("no workspace root")?
            .to_path_buf(),
    )
}

const CHECK: &str = r#"import { Exit, Schema } from "effect";
import { ProbeSchema } from "./schemas.ts";
import type { Probe } from "./types.ts";
import { readFileSync } from "node:fs";
const value: Probe = Schema.decodeUnknownSync(ProbeSchema)({ kind: "item", line: 1, column: 2 });
if (value.kind !== "item" || value.line !== 1) throw new Error("valid flattened value was changed");
const [cases, expected]: [unknown[], boolean[]] = JSON.parse(readFileSync("cases.json", "utf8"));
const actual = cases.map(input => Exit.isSuccess(Schema.decodeUnknownExit(ProbeSchema)(input, { onExcessProperty: "error" })));
if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error(`Serde/Effect admission differs: ${JSON.stringify(actual)}`);
// Exact optional typing remains active: an explicit undefined is not a missing property.
// @ts-expect-error exactOptionalPropertyTypes refuses explicit undefined.
const wrong: Probe = { kind: "item", line: 1, column: 2, label: undefined };
void wrong;
"#;
