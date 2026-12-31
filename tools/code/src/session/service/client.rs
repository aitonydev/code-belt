//! The caller's side of the service: one message on the socket of the service, and the start of a
//! service when none listens to a question that needs one. The caller waits within a bound, and asks
//! whether to stop between. The controls of the kept servers never start a service.

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::thread;
use std::time::Duration;

use ait_core::{Missing, Outcome};
use code_contract::{ProviderStage, Refusal, SessionStatusOutcome, SessionStopOutcome};
use serde::de::DeserializeOwned;

use super::control;
use super::limits::Limits;
use super::place::{Place, check_here, make};
use super::wire::{Message, Question, Reply};
use crate::session::{Budget, REQUEST_BOUND, SessionPolicy, launch};
use crate::{Admission, Code};

/// How long a caller waits for a service that it started to listen.
const START_BOUND: Duration = Duration::from_secs(5);

/// How long a waiting caller sleeps before it asks again whether to stop.
const STOP_CHECK: Duration = Duration::from_millis(50);

/// How long a caller waits for the answer to a control. A stop may settle its servers for up to
/// the keeper's settlement bound, so this is larger.
const CONTROL_BOUND: Duration = Duration::from_secs(10);

/// What a caller is told when the keeper ended its question, which the caller did not ask.
const KEEPER_STOPPED: &str = "the keeper was stopped before it answered: it holds its language servers under a memory \
ceiling, which CODE_BELT_KEEPER_MEMORY_BYTES sets, and `--sessions call` asks a server of this question alone";

/// Why the keeper gave no answer.
#[derive(Debug, Eq, PartialEq)]
enum NoReply {
    /// The caller said stop first.
    Stopped,
    /// No keeper listens, and none was started.
    Absent,
    /// A keeper cannot run here.
    Unreachable(String),
    /// It is at its limit, or it ends.
    Later(String),
    /// The connection to it broke.
    Lost(String),
    /// It could not take the message.
    Refused(String),
}

/// The outcome of a question from the keeper, for a caller whose lifetime asks for it. `None`: the
/// caller answers with a server of its own, because it asked for that, or named no lifetime and no
/// keeper can run here. A keeper that is busy or fails is never replaced by one more server.
pub(crate) fn outcome_of_the_keeper<V, G>(
    sessions: SessionPolicy,
    workspace: &Path,
    question: impl FnOnce() -> Question,
    stop: &dyn Fn() -> bool,
) -> Option<Outcome<V, G, Refusal>>
where
    Outcome<V, G, Refusal>: DeserializeOwned,
{
    if sessions == SessionPolicy::Call {
        return None;
    }
    let question = question();
    let starts = sessions == SessionPolicy::Kept || question.may_need_a_server();
    let message = Message::Ask { workspace: workspace.to_path_buf(), question };
    heard(sessions, asked(&message, starts, stop))
}

/// What the caller makes of the reply. One that stopped itself reads no answer, so a cancelled one
/// says that the keeper was stopped.
fn heard<V, G>(sessions: SessionPolicy, reply: Result<Outcome<V, G, Refusal>, NoReply>) -> Option<Outcome<V, G, Refusal>> {
    match reply {
        Ok(Outcome::Cancelled {}) => Some(failed(KEEPER_STOPPED.to_owned())),
        Ok(outcome) => Some(outcome),
        Err(reason) => unheard(sessions, reason),
    }
}

fn unheard<V, G>(sessions: SessionPolicy, reason: NoReply) -> Option<Outcome<V, G, Refusal>> {
    match reason {
        NoReply::Stopped => Some(Outcome::Cancelled {}),
        NoReply::Absent => None,
        NoReply::Unreachable(_) if sessions == SessionPolicy::Preferred => None,
        NoReply::Unreachable(detail) | NoReply::Later(detail) | NoReply::Lost(detail) | NoReply::Refused(detail) => {
            Some(failed(detail))
        }
    }
}

const fn failed<V, G>(detail: String) -> Outcome<V, G, Refusal> {
    Outcome::Refused { refusal: Refusal::ProviderFailed { stage: ProviderStage::Request, detail } }
}

/// Asks until the keeper takes the question. One that is at its limit or that ends is asked again
/// within a bound.
fn asked<T: DeserializeOwned>(message: &Message, starts: bool, stop: &dyn Fn() -> bool) -> Result<T, NoReply> {
    let bound = Budget::after(REQUEST_BOUND);
    loop {
        match reply_or_again(message, starts, stop) {
            Err(NoReply::Later(_)) if !bound.left().is_zero() => thread::sleep(STOP_CHECK),
            reply => return reply,
        }
    }
}

/// The reply to `message`, which is sent once more when the connection broke: the keeper may have
/// ended between the connection and the question.
fn reply_or_again<T: DeserializeOwned>(message: &Message, starts: bool, stop: &dyn Fn() -> bool) -> Result<T, NoReply> {
    match reply(message, starts, stop) {
        Err(NoReply::Lost(_)) => {
            thread::sleep(STOP_CHECK);
            reply(message, starts, stop)
        }
        reply => reply,
    }
}

fn reply<T: DeserializeOwned>(message: &Message, starts: bool, stop: &dyn Fn() -> bool) -> Result<T, NoReply> {
    if stop() {
        return Err(NoReply::Stopped);
    }
    let line = exchange(connection(starts, stop)?, message, stop)
        .map_err(NoReply::Lost)?
        .ok_or(NoReply::Stopped)?;
    match serde_json::from_slice(&line) {
        Ok(Reply::Answer(answer)) => Ok(answer),
        Ok(Reply::Later(reason)) => Err(NoReply::Later(reason)),
        Ok(Reply::Refused(reason)) => Err(NoReply::Refused(reason)),
        Err(error) => Err(NoReply::Lost(format!(
            "the keeper's answer has another form: {error}"
        ))),
    }
}

/// A connection to the keeper of this machine, which is started when none listens and `starts`.
fn connection(starts: bool, stop: &dyn Fn() -> bool) -> Result<UnixStream, NoReply> {
    let place = Place::of_this_machine().map_err(NoReply::Unreachable)?;
    check_here(&place).map_err(NoReply::Unreachable)?;
    let (stream, without) = if starts {
        (connect_or_start(&place, stop), NoReply::Stopped)
    } else {
        (connect(&place), NoReply::Absent)
    };
    stream.map_err(NoReply::Unreachable)?.ok_or(without)
}

/// The state of the kept servers. A machine with no keeper listening holds none, and no keeper starts.
pub(crate) fn session_status() -> SessionStatusOutcome {
    control_answer(&Message::Status)
        .and_then(|answer| {
            answer.map_or_else(
                || Ok(control::status(Vec::new(), Limits::of_this_machine()?)),
                Ok,
            )
        })
        .unwrap_or_else(|error| control::status_unavailable(keeper_missing(&error)))
}

/// Ends the kept servers of the named workspace. A stop never starts the keeper.
pub(crate) fn session_stop(workspace: &Path) -> SessionStopOutcome {
    let workspace = match Code::open(&Admission { workspace: workspace.to_path_buf(), sessions: SessionPolicy::Call }) {
        Ok(code) => code.workspace().to_owned(),
        Err(refusal) => return Outcome::Refused { refusal },
    };
    match control_answer(&Message::Stop { workspace }) {
        Ok(answer) => answer.unwrap_or_else(|| control::stop(Vec::new())),
        Err(error) => control::stop_unavailable(keeper_missing(&error)),
    }
}

/// What a caller is told when the keeper did not answer its control.
fn keeper_missing(error: &str) -> Missing {
    Missing { what: format!("the keeper of this machine did not answer: {error}"), get_it_with: "code-belt keep".to_owned() }
}

/// Only an absent socket or a stale unlistened socket can become ready after starting the keeper.
fn can_start_keeper(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::NotFound | ErrorKind::ConnectionRefused
    )
}

/// One control message and its answer. `None` when no keeper listens: then no server is held.
fn control_answer<T: DeserializeOwned>(message: &Message) -> Result<Option<T>, String> {
    let budget = Budget::after(CONTROL_BOUND);
    match reply(message, false, &|| budget.left().is_zero()) {
        Ok(answer) => Ok(Some(answer)),
        Err(NoReply::Absent) => Ok(None),
        Err(NoReply::Stopped) => Err(format!("no answer within {} s", CONTROL_BOUND.as_secs())),
        Err(NoReply::Unreachable(reason) | NoReply::Later(reason) | NoReply::Lost(reason) | NoReply::Refused(reason)) => {
            Err(reason)
        }
    }
}

/// Writes one message on `stream` and reads the one line of answer. `None`: `stop` said yes first.
fn exchange(stream: UnixStream, message: &Message, stop: &dyn Fn() -> bool) -> Result<Option<Vec<u8>>, String> {
    let mut line = serde_json::to_string(message).map_err(|error| error.to_string())?;
    line.push('\n');
    let mut writer = &stream;
    match writer.write_all(line.as_bytes()) {
        // A keeper at its limit answers and closes before it reads, so its answer may be waiting.
        Err(error) if error.kind() != ErrorKind::BrokenPipe => return Err(lost(&error)),
        _ => {}
    }
    match stream.set_read_timeout(Some(STOP_CHECK)) {
        // macOS refuses an option of a socket whose other end has closed. A read of it never waits.
        Err(error) if error.kind() != ErrorKind::InvalidInput => return Err(lost(&error)),
        _ => {}
    }
    read_answer(stream, stop)
}

/// The connection to the service failed.
fn lost(error: &std::io::Error) -> String {
    format!("the keeper: {error}")
}

/// Reads the service's one line of answer. `None`: `stop` said yes first.
fn read_answer(stream: UnixStream, stop: &dyn Fn() -> bool) -> Result<Option<Vec<u8>>, String> {
    let mut reader = BufReader::new(stream);
    let mut answer = Vec::new();
    while !answer.ends_with(b"\n") {
        if stop() {
            return Ok(None);
        }
        read_more(&mut reader, &mut answer)?;
    }
    Ok(Some(answer))
}

/// Reads what the service has sent of its answer so far; a read that timed out reads nothing.
fn read_more(reader: &mut BufReader<UnixStream>, answer: &mut Vec<u8>) -> Result<(), String> {
    match reader.read_until(b'\n', answer) {
        Ok(0) => Err("the keeper closed the connection without an answer".to_owned()),
        Ok(_) => Ok(()),
        Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(()),
        Err(error) => Err(lost(&error)),
    }
}

fn connect(place: &Place) -> Result<Option<UnixStream>, String> {
    match UnixStream::connect(place.socket()) {
        Ok(stream) => Ok(Some(stream)),
        Err(error) if can_start_keeper(&error) => Ok(None),
        Err(error) => Err(lost(&error)),
    }
}

/// Admits a connected keeper only after its recorded PID is observed in the owned scope.
fn isolated_connection(place: &Place, stop: &dyn Fn() -> bool, budget: Budget) -> Result<Option<UnixStream>, String> {
    let Some(stream) = connect(place)? else {
        return Ok(None);
    };
    loop {
        if stop() {
            return Ok(None);
        }
        match launch::keeper_isolated(&place.folder) {
            Ok(true) => return Ok(Some(stream)),
            Err(error) if error.kind() == ErrorKind::NotFound && !budget.left().is_zero() => {
                thread::sleep(STOP_CHECK);
            }
            observed => {
                return Err(format!(
                    "keeper_isolation_unavailable: existing keeper has no verified owned scope: {observed:?}"
                ));
            }
        }
    }
}

/// A connection to the service. When none listens, starts one and waits for it, within a bound.
fn connect_or_start(place: &Place, stop: &dyn Fn() -> bool) -> Result<Option<UnixStream>, String> {
    let budget = Budget::after(START_BOUND);
    if let Some(stream) = isolated_connection(place, stop, budget)? {
        return Ok(Some(stream));
    }
    if stop() {
        return Ok(None);
    }
    make(&place.folder).map_err(|error| format!("the keeper folder: {error}"))?;
    check_here(place)?;
    // A keeper that refuses its settings exits where this caller cannot read why, so the caller
    // reads them first and names the variable here.
    Limits::of_this_machine()?;
    let program = std::env::current_exe().map_err(|error| format!("code itself: {error}"))?;
    let mut service = launch::keeper(&program, &place.folder)
        .map_err(|error| format!("keeper_isolation_unavailable: the keeper did not start: {error}"))?;
    // The service outlives this caller. While the caller lives, a thread collects its exit.
    thread::Builder::new()
        .name("code-keeper-exit".to_owned())
        .spawn(move || {
            let _ = service.wait();
        })
        .map_err(|error| format!("the keeper's launcher cannot be observed: {error}"))?;
    while !budget.left().is_zero() {
        if stop() {
            return Ok(None);
        }
        if let Some(stream) = isolated_connection(place, stop, budget)? {
            return Ok(Some(stream));
        }
        thread::sleep(Duration::from_millis(20));
    }
    Err(format!(
        "keeper_isolation_unavailable: the keeper did not listen at {} within {} ms",
        place.socket().display(),
        START_BOUND.as_millis()
    ))
}

#[cfg(test)]
mod tests {
    use std::io::{Error, ErrorKind};

    use ait_core::Outcome;
    use code_contract::{Gap, ProviderStage, Refusal};

    use super::{NoReply, SessionPolicy, can_start_keeper, heard};

    type Answer = Outcome<u8, Gap, Refusal>;

    #[test]
    fn a_keeper_that_answers_and_closes_before_it_reads_is_heard() {
        use std::io::Write as _;
        let (caller, mut keeper) = std::os::unix::net::UnixStream::pair().expect("a pair of sockets");
        keeper.write_all(b"at its limit\n").expect("the answer");
        drop(keeper);
        let answer = super::exchange(caller, &super::Message::Status, &|| false);
        assert_eq!(answer, Ok(Some(b"at its limit\n".to_vec())));
    }

    fn refused(stage: ProviderStage, detail: &str) -> Answer {
        Outcome::Refused { refusal: Refusal::ProviderFailed { stage, detail: detail.to_owned() } }
    }

    #[test]
    fn only_a_machine_without_a_keeper_leaves_the_question_to_its_caller() {
        let unreachable = || Err::<Answer, _>(NoReply::Unreachable("no scope".to_owned()));
        assert_eq!(heard(SessionPolicy::Preferred, unreachable()), None);
        assert_eq!(
            heard(SessionPolicy::Kept, unreachable()),
            Some(refused(ProviderStage::Request, "no scope")),
            "a caller that asked for the kept server is told"
        );
        assert_eq!(
            heard(SessionPolicy::Preferred, Err::<Answer, _>(NoReply::Absent)),
            None
        );
    }

    #[test]
    fn a_keeper_that_is_busy_or_loses_its_server_starts_no_second_one() {
        for sessions in [SessionPolicy::Kept, SessionPolicy::Preferred] {
            assert_eq!(
                heard(
                    sessions,
                    Err::<Answer, _>(NoReply::Later("at its limit".to_owned()))
                ),
                Some(refused(ProviderStage::Request, "at its limit"))
            );
            let lost = || refused(ProviderStage::Start, "the server closed its output");
            assert_eq!(heard(sessions, Ok(lost())), Some(lost()));
        }
    }

    #[test]
    fn a_caller_is_never_told_that_it_cancelled_a_question_that_it_did_not() {
        let stopped = heard(SessionPolicy::Preferred, Ok(Answer::Cancelled {}));
        assert_eq!(
            stopped,
            Some(refused(ProviderStage::Request, super::KEEPER_STOPPED))
        );
        assert_eq!(
            heard(SessionPolicy::Preferred, Err::<Answer, _>(NoReply::Stopped)),
            Some(Answer::Cancelled {})
        );
    }

    #[test]
    fn only_missing_or_refused_sockets_allow_keeper_start() {
        assert!(can_start_keeper(&Error::from(ErrorKind::NotFound)));
        assert!(can_start_keeper(&Error::from(ErrorKind::ConnectionRefused)));
        assert!(!can_start_keeper(&Error::from(ErrorKind::InvalidInput)));
    }
}
