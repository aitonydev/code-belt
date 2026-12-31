use code_contract::{GeneratedEvidenceReason, GeneratedVerdict, GeneratorId, WorkspacePath};

use super::{GeneratorIdentity, ModuleMapObservation, ModuleMapSubject, classify};
use ait_core::program::Sha256;

const STALE: &[u8] = include_bytes!("../../../tests/fixtures/probes/convex-module-map/stale-api.d.ts");
const RESTORED: &[u8] = include_bytes!("../../../tests/fixtures/probes/convex-module-map/convex/_generated/api.d.ts");
const ALPHA: &[u8] = include_bytes!("../../../tests/fixtures/probes/convex-module-map/convex/alpha.ts");
const BETA: &[u8] = include_bytes!("../../../tests/fixtures/probes/convex-module-map/convex/beta.ts");
const KEY: &str = include_str!("../../../tests/fixtures/probes/convex-module-map/module-map-key.json");

fn subject(bytes: &[u8]) -> ModuleMapSubject {
    ModuleMapSubject {
        generator: GeneratorIdentity {
            id: GeneratorId::ConvexApiModuleMap,
            version: "1.45.0".to_owned(),
            executable_sha256: Sha256::new("10702245766b225e70bbf6235fd6b47214fd94b4760d00ffaed8ab0df57ac235").unwrap(),
        },
        owner: WorkspacePath::parse("package.json").unwrap(),
        artifact: WorkspacePath::parse("convex/_generated/api.d.ts").unwrap(),
        source_snapshot: blake3::hash(&[ALPHA, BETA].concat()),
        output_digest: blake3::hash(bytes),
    }
}

#[test]
fn generated_fresh_checks_the_keyed_module_map_against_the_matched_receipt() {
    let key: serde_json::Value = serde_json::from_str(KEY).unwrap();
    assert_eq!(key["stale"]["missing"], "beta");
    assert_eq!(
        key["restored"]["modules"],
        serde_json::json!(["alpha", "beta"])
    );
    let owner = WorkspacePath::parse("package.json").unwrap();
    let output = WorkspacePath::parse("convex/_generated/api.d.ts").unwrap();
    for (output_bytes, expected) in [
        (STALE, GeneratedVerdict::Stale),
        (RESTORED, GeneratedVerdict::Fresh),
    ] {
        let result = classify(
            &owner,
            &output,
            blake3::hash(output_bytes),
            subject(output_bytes),
            Some(&ModuleMapObservation {
                subject: subject(output_bytes),
                observed_blocks: blake3::hash(output_bytes),
                expected_blocks: blake3::hash(RESTORED),
            }),
        );
        let (evidence, verdict) = result.unwrap();
        assert_eq!(verdict, expected);
        assert_eq!(
            (evidence.owner, evidence.output),
            (owner.clone(), output.clone())
        );
        assert_eq!(
            evidence.output_digest,
            blake3::hash(output_bytes).to_hex().as_str()
        );
    }
}

#[test]
fn generated_fresh_rejects_missing_and_crossed_receipts() {
    let current = subject(STALE);
    let (owner, output) = (current.owner, current.artifact);
    let missing = classify(
        &owner,
        &output,
        blake3::hash(RESTORED),
        subject(RESTORED),
        None,
    );
    assert_eq!(missing, Err(GeneratedEvidenceReason::ObservationMissing));

    let crossed = classify(
        &owner,
        &output,
        blake3::hash(STALE),
        subject(STALE),
        Some(&ModuleMapObservation {
            subject: subject(RESTORED),
            observed_blocks: blake3::hash(RESTORED),
            expected_blocks: blake3::hash(RESTORED),
        }),
    );
    assert_eq!(crossed, Err(GeneratedEvidenceReason::ObservationMismatch));
}
