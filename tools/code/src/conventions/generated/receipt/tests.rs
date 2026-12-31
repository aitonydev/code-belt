use std::path::Path;

use ait_core::program::Sha256;
use ait_process::Input;
use code_contract::{GeneratedEvidenceReason, GeneratedVerdict, GeneratorId, WorkspacePath};
use serde_json::json;

use super::super::{GeneratorIdentity, ModuleMapSubject, compare};
use super::{Blocks, accept, package_prefix, request};

const FRESH: &str = include_str!("../../../../tests/fixtures/probes/convex-module-map/convex/_generated/api.d.ts");
const STALE: &str = include_str!("../../../../tests/fixtures/probes/convex-module-map/stale-api.d.ts");
const IMPORT_ALPHA: &str = r#"import type * as alpha from "../alpha.js";"#;
const IMPORTS: &str = concat!(
    "import type * as alpha from \"../alpha.js\";\n",
    "import type * as beta from \"../beta.js\";"
);
const MAP: &str = "  alpha: typeof alpha;\n  beta: typeof beta;";

fn path(path: &str) -> WorkspacePath {
    WorkspacePath::parse(path).unwrap()
}

fn subject(output: &str) -> ModuleMapSubject {
    ModuleMapSubject {
        generator: GeneratorIdentity {
            id: GeneratorId::ConvexApiModuleMap,
            version: "1.45.0".to_owned(),
            executable_sha256: Sha256::new("10702245766b225e70bbf6235fd6b47214fd94b4760d00ffaed8ab0df57ac235").unwrap(),
        },
        owner: path("apps/garden/package.json"),
        artifact: path("apps/garden/convex/_generated/api.d.ts"),
        source_snapshot: blake3::hash(b"independent module inventory"),
        output_digest: blake3::hash(output.as_bytes()),
    }
}

fn json_receipt(imports: &str, api_map: &str) -> Vec<u8> {
    let value = json!({
        "schema": "convex-api-module-map/1",
        "modules": ["convex/alpha.ts", "convex/beta.ts"],
        "observed": { "imports": imports, "apiMap": api_map },
        "expected": { "imports": IMPORTS, "apiMap": MAP }
    });
    let mut encoded = serde_json::to_vec(&value).unwrap();
    encoded.push(b'\n');
    encoded
}

fn modules() -> [WorkspacePath; 2] {
    [path("convex/alpha.ts"), path("convex/beta.ts")]
}

#[test]
fn only_a_bound_receipt_can_settle_freshness() {
    for (status, output, receipt, verdict) in [
        (
            0,
            FRESH,
            json_receipt(IMPORTS, MAP),
            GeneratedVerdict::Fresh,
        ),
        (
            1,
            STALE,
            json_receipt(IMPORT_ALPHA, "  alpha: typeof alpha;"),
            GeneratedVerdict::Stale,
        ),
    ] {
        let current = subject(output);
        let observation = accept(status, &receipt, subject(output), &modules(), output).unwrap();
        assert_eq!(compare(&current, Some(&observation)), Ok(verdict));
        assert_eq!(observation.subject, current);
    }
}

#[test]
fn carriage_returns_in_either_expected_block_leave_the_receipt_unread() {
    for field in ["imports", "apiMap"] {
        let mut receipt: serde_json::Value = serde_json::from_slice(&json_receipt(IMPORTS, MAP)).unwrap();
        receipt["expected"][field] = json!("\r");
        let mut encoded = serde_json::to_vec(&receipt).unwrap();
        encoded.push(b'\n');
        assert_eq!(
            accept(0, &encoded, subject(FRESH), &modules(), FRESH).err(),
            Some(GeneratedEvidenceReason::ObservationMissing)
        );
    }
}

#[test]
fn incomplete_or_crossed_checker_evidence_stays_a_gap() {
    let json = json_receipt(IMPORTS, MAP);
    for (status, receipt, inventory, output, reason) in [
        (
            2,
            json.as_slice(),
            modules().to_vec(),
            FRESH,
            GeneratedEvidenceReason::ObservationMissing,
        ),
        (
            0,
            br#"{"schema":"convex-api-module-map/1","schema":"convex-api-module-map/1"}
"#,
            modules().to_vec(),
            FRESH,
            GeneratedEvidenceReason::ObservationMissing,
        ),
        (
            1,
            json.as_slice(),
            modules().to_vec(),
            FRESH,
            GeneratedEvidenceReason::ObservationMismatch,
        ),
        (
            0,
            json.as_slice(),
            vec![path("convex/beta.ts"), path("convex/alpha.ts")],
            FRESH,
            GeneratedEvidenceReason::ObservationMismatch,
        ),
        (
            0,
            json.as_slice(),
            modules().to_vec(),
            STALE,
            GeneratedEvidenceReason::ObservationMismatch,
        ),
    ] {
        assert_eq!(
            accept(status, receipt, subject(output), &inventory, output).err(),
            Some(reason),
        );
    }

    let changed = format!("{FRESH}// unrelated bytes changed\n");
    assert_eq!(
        accept(0, &json, subject(FRESH), &modules(), &changed).err(),
        Some(GeneratedEvidenceReason::ObservationMismatch),
    );
}

#[test]
fn cwd_comes_from_the_admitted_owner_and_checker_arguments_are_fixed() {
    let current = subject(FRESH);
    assert_eq!(
        package_prefix(&current.owner, &current.artifact),
        Some(Path::new("apps/garden")),
    );
    let fixed = path("convex/_generated/api.d.ts");
    assert_eq!(package_prefix(&current.owner, &fixed), None);
    assert_eq!(
        package_prefix(&path("package.json"), &fixed),
        Some(Path::new("")),
    );

    let launch = request(
        Path::new("/operator/bin/bun"),
        Path::new("/operator/scripts/convex-module-map.ts"),
        Path::new("/operator/bunfig.toml"),
        Path::new("/workspace/apps/garden"),
    );
    assert_eq!(launch.program, "/operator/bin/bun");
    assert_eq!(launch.cwd, Path::new("/workspace/apps/garden"));
    assert!(launch.environment.is_empty());
    assert!(matches!(launch.stdin, Input::Closed));
    assert_eq!(
        launch.args,
        [
            "--config=/operator/bunfig.toml",
            "--no-env-file",
            "--no-install",
            "/operator/scripts/convex-module-map.ts",
            "--check",
            "--json",
        ]
    );
}

#[test]
fn digest_frames_utf8_byte_lengths_in_import_then_map_order() {
    let pair = Blocks { imports: "é".to_owned(), api_map: "a".to_owned() };
    let independently_framed = b"\x02\0\0\0\0\0\0\0\xc3\xa9\x01\0\0\0\0\0\0\0a";
    assert_eq!(pair.digest(), Ok(blake3::hash(independently_framed)));
}
