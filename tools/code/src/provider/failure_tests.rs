use super::{Failure, loading_failure};
use crate::session::{FailureKind, NoAnswer};
use code_contract::{ProviderStage, Refusal};

#[test]
fn invalidations_are_replayed_a_bounded_number_of_times_and_a_timeout_is_not() {
    use super::replay_modified;
    for (first, second, calls, succeeds) in [
        (FailureKind::ContentModified, None, 2, true),
        (
            FailureKind::ContentModified,
            Some(FailureKind::ContentModified),
            8,
            false,
        ),
        (FailureKind::Unsettled, None, 1, false),
        (FailureKind::Permanent, None, 1, false),
    ] {
        let mut asked = 0;
        let answer = replay_modified(|| {
            asked += 1;
            match (asked, second) {
                (1, _) => Err(NoAnswer::Failed(first, "first".to_owned())),
                (_, Some(kind)) => Err(NoAnswer::Failed(kind, "second".to_owned())),
                _ => Ok(42),
            }
        });
        assert_eq!(asked, calls);
        assert_eq!(answer.is_ok(), succeeds);
    }
}

#[test]
fn transient_protocol_failures_are_readiness_gaps_and_permanent_errors_are_not() {
    for (kind, detail, transient) in [
        (
            FailureKind::Unsettled,
            "textDocument/documentSymbol: no answer within 20000 ms",
            true,
        ),
        (
            FailureKind::ContentModified,
            "textDocument/references: the analysis moved on",
            true,
        ),
        (
            FailureKind::Unsettled,
            "textDocument/documentSymbol: the request was dropped",
            true,
        ),
        (
            FailureKind::Permanent,
            "textDocument/documentSymbol: method not found",
            false,
        ),
        (
            FailureKind::Permanent,
            "textDocument/documentSymbol: server cancelled",
            false,
        ),
        (
            FailureKind::Permanent,
            "the provider returned malformed JSON",
            false,
        ),
    ] {
        let failure = Failure::from(NoAnswer::Failed(kind, detail.to_owned()));
        assert_eq!(loading_failure(&failure), transient.then_some(detail));
    }
    assert_eq!(loading_failure(&Failure::Cancelled), None);
}

/// The text "content modified" was the only signal the old code had for a transient failure. A
/// permanent refusal that happens to say it must not become a readiness gap.
#[test]
fn a_permanent_refusal_is_not_transient_because_its_text_says_content_modified() {
    let failure = Failure::Refused(Refusal::ProviderFailed {
        stage: ProviderStage::Request,
        detail: "textDocument/references: content modified".to_owned(),
    });
    assert_eq!(loading_failure(&failure), None);
}

#[test]
fn a_go_file_that_the_build_leaves_out_says_how_to_ask_again() {
    for (said, advised) in [
        (
            "textDocument/references: no package metadata for file file:///w/help.go",
            true,
        ),
        ("textDocument/references: no identifier found", false),
    ] {
        let failure = Failure::from(NoAnswer::Failed(FailureKind::Permanent, said.to_owned()));
        let Failure::Refused(Refusal::ProviderFailed { detail, .. }) = failure else {
            panic!("a permanent failure is refused");
        };
        assert!(detail.starts_with(said), "{detail}");
        assert_eq!(detail.contains("GOFLAGS=-tags="), advised, "{detail}");
    }
}
