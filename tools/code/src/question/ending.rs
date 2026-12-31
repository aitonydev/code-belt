//! How a question ends: the answer that settles it, or the reason it has none.

use ait_core::{Missing, Outcome};
use code_contract::{ProviderStage, Refusal};

use crate::provider::Failure;
use crate::session::NoAnswer;

/// Why a question has no answer.
#[derive(Clone, Debug)]
pub(crate) enum Ending {
    Refused(Refusal),
    Unavailable(Missing),
    Cancelled,
}

impl Ending {
    pub(crate) fn check_stop(stop: &dyn Fn() -> bool) -> Result<(), Self> {
        if stop() { Err(Self::Cancelled) } else { Ok(()) }
    }

    pub(crate) const fn start_failed(detail: String) -> Self {
        Self::Refused(Refusal::ProviderFailed { stage: ProviderStage::Start, detail })
    }
}

/// Whether a question ended because its caller stopped it. The server of that question is as fit for
/// the next one as before: the session told it to drop the request, and passes over a late answer.
pub(crate) trait Interrupted {
    fn interrupted(&self) -> bool;
}

impl Interrupted for Ending {
    fn interrupted(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl Interrupted for Failure {
    fn interrupted(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl Interrupted for NoAnswer {
    fn interrupted(&self) -> bool {
        matches!(self, Self::Stopped)
    }
}

/// A refusal is never the caller's stop.
impl Interrupted for Refusal {
    fn interrupted(&self) -> bool {
        false
    }
}

/// Whether the server that gave `result` can answer the next question.
pub(crate) fn leaves_it_fit<T, E: Interrupted>(result: &Result<T, E>) -> bool {
    result
        .as_ref()
        .map_or_else(Interrupted::interrupted, |_| true)
}

impl From<Refusal> for Ending {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl From<Failure> for Ending {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Refused(refusal) | Failure::Transient(refusal) => Self::Refused(refusal),
            Failure::Cancelled => Self::Cancelled,
        }
    }
}

impl<T, G> From<Ending> for Outcome<T, G, Refusal> {
    fn from(ending: Ending) -> Self {
        match ending {
            Ending::Refused(refusal) => Self::Refused { refusal },
            Ending::Unavailable(missing) => Self::Unavailable { missing },
            Ending::Cancelled => Self::Cancelled {},
        }
    }
}

/// The outcome of a question, or of the ending that stopped it.
pub(crate) fn settled<T, G>(result: Result<Outcome<T, G, Refusal>, Ending>) -> Outcome<T, G, Refusal> {
    result.unwrap_or_else(Outcome::from)
}

/// How often a question that reads is asked in all when others keep saving what it reads.
const ATTEMPTS: usize = 3;

/// Asks a question that only reads, and asks it again when a file that it read has changed
/// meanwhile, as its caller would. Agents that share a worktree save while others ask.
pub(crate) fn steady<T>(ask: impl Fn() -> Result<T, Ending>) -> Result<T, Ending> {
    with_retries(|_| ask())
}

#[derive(Clone, Copy)]
pub(super) enum Attempt {
    Retryable,
    Last,
}

/// The last read can report a gap when another retry would be unbounded.
pub(super) fn with_retries<T>(ask: impl Fn(Attempt) -> Result<T, Ending>) -> Result<T, Ending> {
    for _ in 1..ATTEMPTS {
        let result = ask(Attempt::Retryable);
        if !matches!(
            result,
            Err(Ending::Refused(Refusal::SnapshotChanged { .. }))
        ) {
            return result;
        }
    }
    ask(Attempt::Last)
}

/// Settles a user-facing answer only when it examined at least one member.
pub(crate) fn settled_answer<T, G>(result: Result<Outcome<T, G, Refusal>, Ending>) -> Outcome<T, G, Refusal> {
    match settled(result) {
        Outcome::Answered { coverage, .. } if coverage.population == 0 => Outcome::Refused { refusal: no_supported_sources() },
        Outcome::Incomplete { coverage, .. } if coverage.population() == 0 => {
            Outcome::Refused { refusal: no_supported_sources() }
        }
        outcome => outcome,
    }
}

/// The refusal when no source member was examined.
pub(crate) fn no_supported_sources() -> Refusal {
    Refusal::WorkspaceNotRead { reason: "the workspace has no source files supported by this question".to_owned() }
}

/// The refusal when the answer of the provider cannot be read.
pub(crate) const fn answer_failed(detail: String) -> Ending {
    Ending::Refused(Refusal::ProviderFailed { stage: ProviderStage::Answer, detail })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_question_is_asked_again_while_others_save_what_it_reads_and_at_most_three_times() {
        let file = || code_contract::WorkspacePath::parse("a.ts").unwrap_or_else(|_| unreachable!());
        let saved = || Ending::Refused(Refusal::SnapshotChanged { file: file() });
        for (saves, asked, answered) in [(0, 1, true), (2, 3, true), (3, 3, false)] {
            let asks = Cell::new(0);
            let ended = steady(|| {
                asks.set(asks.get() + 1);
                if asks.get() > saves {
                    Ok(())
                } else {
                    Err(saved())
                }
            });
            assert_eq!(
                (asks.get(), ended.is_ok()),
                (asked, answered),
                "{saves} saves"
            );
        }
        let asks = Cell::new(0);
        let ended: Result<(), _> = steady(|| {
            asks.set(asks.get() + 1);
            Err(Ending::Cancelled)
        });
        assert!(ended.is_err_and(|ending| ending.interrupted()));
        assert_eq!(asks.get(), 1, "another ending is not asked again");
    }
}
