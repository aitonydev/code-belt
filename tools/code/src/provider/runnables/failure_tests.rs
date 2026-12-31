use super::*;
use code_contract::{ProviderStage, Refusal};

#[test]
fn failed_native_requests_are_scoped_missing_evidence_and_cancellation_stays_cancelled() {
    let file = WorkspacePath::parse("src/main.rs").expect("source");
    for failure in [
        Failure::Refused(Refusal::ProviderFailed {
            stage: ProviderStage::Request,
            detail: "unsupported native request".to_owned(),
        }),
        Failure::Transient(Refusal::ProviderFailed {
            stage: ProviderStage::Request,
            detail: "native analysis has not settled".to_owned(),
        }),
    ] {
        let evidence = scoped_result(&file, Err(failure)).unwrap_or_else(|_| panic!("request failures retain scoped evidence"));
        assert_eq!(evidence.runnables, []);
        assert!(
            matches!(&evidence.gaps[..], [Gap::NoVerdict { file: scoped, at, reason, .. }] if scoped == &file && at.is_empty() && reason.contains("native runnable evidence"))
        );
    }
    assert!(matches!(
        scoped_result(&file, Err(Failure::Cancelled)),
        Err(Failure::Cancelled)
    ));
}
