//! How a session starts. Its transport owns the server and both pipes until cleanup is verified.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ait_process::{ChildBounds, StartError as ChildStartError};

use super::budget::{Budget, SETTLEMENT};
use super::launch::Launch;
use super::owned_transport::{SessionStartFailure as TransportStartFailure, SessionTransport};
use super::{NotStarted, PendingSession, Session, SessionStartFailure};

// A semantic reply up to this size is kept; a larger frame is passed over and named.
const FRAME_LIMIT: usize = 16 << 20;
const STDERR_TAIL: usize = 4 << 10;
const POLL_INTERVAL: Duration = Duration::from_millis(5);

impl Session {
    /// Starts the language server `program` in `folder`, if `budget` is not yet spent.
    pub(crate) fn start(
        folder: &Path,
        program: &'static str,
        arguments: &[&str],
        budget: Budget,
        build_folder: Option<&Path>,
    ) -> Result<Self, SessionStartFailure> {
        let mut launch = Launch::resolve(folder, program, arguments).map_err(SessionStartFailure::BeforeStart)?;
        launch.cargo_build_folder = build_folder.map(Path::to_owned);
        Self::from_launch(&launch, folder, budget)
    }

    pub(crate) fn start_bundle(
        folder: &Path,
        program: &Path,
        script: PathBuf,
        arguments: &[&str],
        budget: Budget,
    ) -> Result<Self, SessionStartFailure> {
        Self::from_launch(&Launch::bundle(program, script, arguments), folder, budget)
    }

    /// Starts one admitted launch candidate and retains any child started during a failed setup.
    pub(super) fn from_launch(launch: &Launch, folder: &Path, budget: Budget) -> Result<Self, SessionStartFailure> {
        if budget.left().is_zero() {
            return Err(SessionStartFailure::BeforeStart(NotStarted::Failed(
                "the budget ended before the server started".to_owned(),
            )));
        }
        let mut last_failure = "the launch had no admitted program".to_owned();
        for command in launch.commands(folder) {
            match SessionTransport::spawn(command, child_bounds(), budget.deadline(), &|| false) {
                Ok(transport) => {
                    return Ok(Self {
                        transport: Some(Box::new(transport)),
                        pending: None,
                        ended: None,
                        closed: None,
                        next_id: 1,
                        bound: super::REQUEST_BOUND,
                        workspace: folder.to_path_buf(),
                        schema_content_remaining: super::SCHEMA_CONTENT_LIMIT,
                        leaving: Vec::new(),
                        startup: Some(budget),
                    });
                }
                Err(TransportStartFailure::Started { detail, ending, owner }) => {
                    return Err(SessionStartFailure::Started { detail, owner: PendingSession::new(ending, owner) });
                }
                Err(TransportStartFailure::Process(error)) => match error {
                    ChildStartError::Started { ending, owner } => {
                        let transport = SessionTransport::from_child(*owner, FRAME_LIMIT);
                        return Err(SessionStartFailure::Started {
                            detail: "the provider child started before setup failed".to_owned(),
                            owner: PendingSession::new(ending, Box::new(transport)),
                        });
                    }
                    other => last_failure = start_reason(other),
                },
            }
        }
        Err(SessionStartFailure::BeforeStart(NotStarted::Failed(
            last_failure,
        )))
    }

    /// The same session with another request bound: a profile that needs longer, or a test that
    /// must reach the bound.
    pub(crate) const fn with_bound(mut self, bound: Duration) -> Self {
        self.bind(bound);
        self
    }

    /// Sets the request bound of a session in use: a longer one for a slow first answer.
    pub(crate) const fn bind(&mut self, bound: Duration) {
        self.bound = bound;
    }

    #[cfg(test)]
    pub(super) fn child_id(&self) -> Option<u32> {
        self.transport.as_ref().map(|transport| transport.id())
    }

    /// A session on a child that a test starts in place of a language server.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn of_child(command: ait_process::ChildCommand) -> Result<Self, String> {
        let deadline = Budget::after(Duration::from_secs(5)).deadline();
        let transport =
            SessionTransport::spawn(command, child_bounds(), deadline, &|| false).map_err(|error| format!("{error:?}"))?;
        Ok(Self::from_transport(transport))
    }

    #[cfg(all(test, target_os = "linux"))]
    fn from_transport(transport: SessionTransport) -> Self {
        Self {
            transport: Some(Box::new(transport)),
            pending: None,
            ended: None,
            closed: None,
            next_id: 1,
            bound: super::REQUEST_BOUND,
            workspace: PathBuf::new(),
            schema_content_remaining: super::SCHEMA_CONTENT_LIMIT,
            leaving: Vec::new(),
            startup: None,
        }
    }
}

const fn child_bounds() -> ChildBounds {
    ChildBounds {
        stdout_pending_bytes: FRAME_LIMIT,
        stderr_tail_bytes: STDERR_TAIL,
        grace: Duration::ZERO,
        settlement: SETTLEMENT,
        poll_interval: POLL_INTERVAL,
    }
}

fn start_reason(error: ChildStartError) -> String {
    match error {
        ChildStartError::Cancelled => "the provider start was cancelled".to_owned(),
        ChildStartError::Deadline => "the budget ended before the provider started".to_owned(),
        ChildStartError::InvalidBounds => "the provider process bounds are invalid".to_owned(),
        ChildStartError::Spawn(error) => error.to_string(),
        ChildStartError::Started { .. } => "the provider child started before setup failed".to_owned(),
    }
}

#[cfg(test)]
#[path = "../../tests/process/internal/session_frames.rs"]
mod process;
