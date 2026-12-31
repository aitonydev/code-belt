//! How a failed request of the language server ends a question: a refusal, a cancellation, or a
//! wait for a server that has not finished loading.

use code_contract::{ProviderStage, Refusal};

use crate::session::{FailureKind, NoAnswer};

pub(crate) enum Failure {
    Refused(Refusal),
    /// The server had not settled its answer: a question waits for it, as `loading_failure` says.
    /// It carries the same refusal as `Refused`, so a consumer that does not wait treats it alike.
    Transient(Refusal),
    Cancelled,
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl From<NoAnswer> for Failure {
    fn from(none: NoAnswer) -> Self {
        match none {
            NoAnswer::Stopped => Self::Cancelled,
            NoAnswer::Failed(kind, detail) => {
                let detail = with_the_way_on(detail);
                let refusal = Refusal::ProviderFailed { stage: ProviderStage::Request, detail };
                match kind {
                    FailureKind::Permanent | FailureKind::Declined => Self::Refused(refusal),
                    FailureKind::ContentModified | FailureKind::Unsettled => Self::Transient(refusal),
                }
            }
        }
    }
}

/// gopls loads one build: a file that a build tag or another platform selects is in no package of it.
pub(super) fn with_the_way_on(detail: String) -> String {
    if !detail.contains("no package metadata for file") {
        return detail;
    }
    format!(
        "{detail}. This build leaves the file out: read its `//go:build` line, then ask again with GOFLAGS=-tags=<tag>, or with GOOS or GOARCH set"
    )
}

pub(crate) fn failed(detail: impl Into<String>) -> Failure {
    Failure::Refused(Refusal::ProviderFailed { stage: ProviderStage::Answer, detail: detail.into() })
}

/// How often a request is asked again when the texts that Code Belt gave just before it move the
/// analysis on. A server takes in many texts in a few steps, and each step drops the request.
const REPLAYS: usize = 8;

/// Replays analysis invalidations against the same opened source snapshot, a bounded number of
/// times. A timeout, cancellation and permanent errors keep their normal ending.
pub(super) fn replay_modified<T>(mut ask: impl FnMut() -> Result<T, NoAnswer>) -> Result<T, NoAnswer> {
    for _ in 1..REPLAYS {
        match ask() {
            Err(NoAnswer::Failed(FailureKind::ContentModified, _)) => {}
            answer => return answer,
        }
    }
    ask()
}

/// The detail of a transient failure: an analysis that the server changed under the request, or
/// a bounded request without a stable answer. These responses do not establish an empty symbol
/// population.
pub(super) const fn loading_failure(failure: &Failure) -> Option<&str> {
    let Failure::Transient(Refusal::ProviderFailed { detail, .. }) = failure else {
        return None;
    };
    Some(detail.as_str())
}

#[cfg(test)]
#[path = "failure_tests.rs"]
mod readiness_tests;
