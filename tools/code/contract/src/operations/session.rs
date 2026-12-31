//! `session status` and `session stop`: the kept language servers of this machine, read and ended.
//!
//! Both operations ask the machine's keeper. Stop addresses the workspace selected by the caller.
//!
//! No answer holds a count. A caller counts the list of an answer, and `cap` and `inflight_limit`
//! are configured values of the keeper, not counts of anything in the answer.
use ait_core::{Effect, HostOption, Operation, Outcome, OutcomeKind, Properties};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::Refusal;

/// `--sessions`, which sits beside the request of every question that may start a language
/// server: `call` starts a server for this question alone, `kept` asks the one that the keeper of
/// this machine holds for the workspace. The command line spells the values the same way.
pub(crate) const SESSIONS: &[HostOption] = &[HostOption::choice("sessions", &["call", "kept"])];

/// Asks which kept servers run on this machine, and what limits their keeper holds.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionStatus {}

/// One kept server, by the folder of the workspace that it serves, and what status can say of it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerStatus {
    /// The folder of the workspace that the server serves.
    pub workspace: String,
    /// Whether a question holds the session, or whether its server runs when no question does.
    pub state: ServerState,
}

/// What `session status` can say of one kept session without waiting for a question.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ServerState {
    /// A question holds the session now. Status does not wait for the question, so it does not say
    /// whether the server runs.
    Active {},
    /// No question holds the session. The server runs, or it does not: a held server whose process
    /// has ended is not running.
    Idle {
        /// Whether the server still runs.
        running: bool,
    },
}

/// The kept servers of this machine, and the configured limits of their keeper.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionStatusAnswer {
    /// Every server that the keeper holds, in the order of their folders.
    pub servers: Vec<ServerStatus>,
    /// The most servers that the keeper holds at once.
    #[specta(type = ait_core::PositiveU32)]
    pub cap: u32,
    /// The most questions that the keeper answers at once.
    #[specta(type = ait_core::PositiveU32)]
    pub inflight_limit: u32,
}

/// Ends the kept session for the workspace and waits for it to settle.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionStop {}

/// One kept server that stop ended, or could not observe to end.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoppedSession {
    /// The folder of the workspace that the server served.
    pub workspace: String,
    /// How the server settled.
    pub settlement: SessionSettlement,
}

/// How the server of one workspace settled when stop ended it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionSettlement {
    /// The server and the work that it started are gone.
    Reaped {},
    /// The server could not be observed to end, so it may still run.
    Unsettled {
        /// What stopped the observation, in words.
        reason: String,
    },
}

/// The kept session that stop asked to end, if the workspace had one.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionStopAnswer {
    /// Every server that stop asked to end, with how it settled.
    pub sessions: Vec<StoppedSession>,
}

/// One server that stop could not observe to end. Its settlement is also listed in the answer.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionGap {
    /// The server of this workspace could not be observed to end.
    Unsettled {
        /// The folder of the workspace that the server served.
        workspace: String,
        /// What stopped the observation, in words.
        reason: String,
    },
}

/// How one `session status` ends: `answered`, or `unavailable` when the keeper does not answer. It
/// gives no gap.
pub type SessionStatusOutcome = Outcome<SessionStatusAnswer, SessionGap, Refusal>;

/// Stop is answered after settlement or when no session was held, and incomplete when settlement
/// cannot be verified. It refuses an invalid workspace.
pub type SessionStopOutcome = Outcome<SessionStopAnswer, SessionGap, Refusal>;

impl Operation for SessionStatus {
    const KEY: &'static str = "session-status";
    const COMMAND: &'static str = "code-belt session status";
    const QUESTION: &'static str = "Which kept servers of this machine run, and what limits does their keeper hold?";
    const PROPERTIES: Properties = Properties::READ;
    const ENDINGS: &'static [OutcomeKind] = &[OutcomeKind::Answered, OutcomeKind::Unavailable];
    type Answer = SessionStatusAnswer;
    type Gap = SessionGap;
    type Refusal = Refusal;
}

impl Operation for SessionStop {
    const KEY: &'static str = "session-stop";
    const COMMAND: &'static str = "code-belt session stop";
    const QUESTION: &'static str = "Ends the kept session for a workspace and reports its settlement.";
    const PROPERTIES: Properties = Properties::of(Effect::LocalWrite).idempotent();
    const ENDINGS: &'static [OutcomeKind] = &[
        OutcomeKind::Answered,
        OutcomeKind::Incomplete,
        OutcomeKind::Refused,
        OutcomeKind::Unavailable,
    ];
    type Answer = SessionStopAnswer;
    type Gap = SessionGap;
    type Refusal = Refusal;
}
