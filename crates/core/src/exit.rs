use crate::OutcomeKind;

/// The process status when the input was not a well-formed call.
pub const PROTOCOL_ERROR_EXIT: u8 = 64;

/// The process status when the client or its transport failed.
pub const CLIENT_FAILURE_EXIT: u8 = 70;

/// The process status of an answer whose expectation is not met.
///
/// A caller can put an expectation on a question, for example "nothing refers to this". The
/// answer is then read as yes or no. Yes is the status of an answer; this is the status of no.
pub const EXPECTATION_NOT_MET_EXIT: u8 = 1;

/// The process status that tells a caller how an operation ended.
///
/// A caller must be able to tell an answer from an incomplete answer, a refusal and an operation
/// that could not run, without reading the output.
pub const fn exit_code(kind: OutcomeKind) -> u8 {
    match kind {
        OutcomeKind::Answered => 0,
        OutcomeKind::Incomplete => 2,
        OutcomeKind::Refused => 3,
        OutcomeKind::Unavailable => 4,
        OutcomeKind::Cancelled => 130,
    }
}
