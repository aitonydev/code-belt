//! The service's side: it listens on the socket of its folder, admits each message within the limit
//! of questions in flight, and answers it with the kept servers. When it is told to stop, it drains.

use std::io::ErrorKind;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use self::requests::{answer, answer_draining, turn_away};
use self::slots::Slots;
use super::limits::Limits;
use super::place::{Place, bind, check_here, make};
use crate::question::Servers;
use crate::session::launch::{KeeperBound, Temporary};
use crate::session::{Budget, Settlement};

mod memory;
mod requests;
mod slots;

/// How long the questions in flight may take to end once the service is told to stop.
const DRAIN: Duration = Duration::from_secs(2);

/// How long one `session stop` may take to settle the servers that it ends.
const SETTLE_BOUND: Duration = Duration::from_secs(5);

/// How often the service asks whether to stop while it waits for a caller.
const POLL: Duration = Duration::from_millis(20);

/// Runs the keeper of this machine until `stop` says yes or it is idle. It ends at once when
/// another keeper listens already.
///
/// # Errors
///
/// When its limits, folder or socket cannot be read or made. Cleanup that is not verified does not
/// return: the keeper keeps its owners and its runtime markers until it is (see `drain`).
pub fn keep(stop: &dyn Fn() -> bool) -> Result<(), String> {
    // Read first: a refused setting must leave no socket or pid marker behind.
    let limits = Limits::of_this_machine()?;
    let place = Place::of_this_machine()?;
    make(&place.folder).map_err(|error| format!("{}: {error}", place.folder.display()))?;
    check_here(&place)?;
    let bound = crate::session::launch::enter_keeper_scope(&place.folder)
        .map_err(|error| format!("keeper_isolation_unavailable: {error}"))?;
    if matches!(bound, KeeperBound::Own(_)) {
        memory::observable().map_err(|error| format!("keeper_isolation_unavailable: {error}"))?;
    }
    let Some(listener) = bind(&place)? else {
        return Ok(());
    };
    let failed = |error: std::io::Error| format!("{}: {error}", place.folder.display());
    let temporary = Temporary::make(&place.folder).map_err(|error| format!("the keeper's temporary folder: {error}"))?;
    place.publish_pid().map_err(failed)?;
    listener.set_nonblocking(true).map_err(failed)?;
    let keeper = Arc::new(Keeper {
        limits,
        slots: Slots::new(usize_of(limits.inflight)),
        servers: Servers::of_the_keeper(usize_of(limits.cap)),
        draining: AtomicBool::new(false),
    });
    let ended = AtomicBool::new(false);
    thread::scope(|scope| {
        if let Some(watched) = memory::watched(&bound) {
            let (servers, ended) = (&keeper.servers, &ended);
            scope.spawn(move || memory::watch(servers, &watched, ended));
        }
        serve(&listener, &keeper, stop);
        drain(&listener, &keeper);
        ended.store(true, Ordering::SeqCst);
    });
    // Deleted while the socket is still held, so that it is never the folder of a next keeper.
    drop(temporary);
    let _ = std::fs::remove_file(place.socket());
    let _ = std::fs::remove_file(place.pid());
    let _ = std::fs::remove_file(place.folder.join("keeper.unit"));
    let _ = std::fs::remove_file(place.folder.join("keeper.own"));
    Ok(())
}

/// Admits callers until `stop` says yes or the keeper is idle.
fn serve(listener: &UnixListener, keeper: &Arc<Keeper>, stop: &dyn Fn() -> bool) {
    while !stop() {
        match listener.accept() {
            Ok((stream, _)) => admit(stream, keeper, answer),
            Err(error) if keeper.may_end(&error) => break,
            Err(error) => wait_after_accept(listener, error.kind()),
        }
    }
}

// The timeout bounds the next stop and idle check. An arriving request
// should wake the keeper immediately, even in the middle of that interval.
fn wait_after_accept(listener: &UnixListener, error: ErrorKind) {
    if error != ErrorKind::WouldBlock || wait_for_caller(listener, POLL).is_err() {
        // Resource errors such as EMFILE can leave the listener readable.
        thread::sleep(POLL);
    }
}

fn wait_for_caller(listener: &UnixListener, interval: Duration) -> rustix::io::Result<usize> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    let timeout = Timespec::try_from(interval).map_err(|_| rustix::io::Errno::INVAL)?;
    poll(&mut [PollFd::new(listener, PollFlags::IN)], Some(&timeout))
}

/// The state that every caller of the service shares.
struct Keeper {
    limits: Limits,
    slots: Slots,
    servers: Arc<Servers>,
    /// Set when the service drains: the questions in flight are asked to stop.
    draining: AtomicBool,
}

impl Keeper {
    /// Whether the keeper may end after `accepted` found no caller waiting: it holds no server, and
    /// no question came for the idle time. Ending the idle servers is the effect of asking.
    fn may_end(&self, accepted: &std::io::Error) -> bool {
        accepted.kind() == ErrorKind::WouldBlock && self.servers.reap(self.limits.idle) && self.slots.idle_for(self.limits.idle)
    }
}

/// A count of the limits as the containers of the service hold it.
fn usize_of(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// Admits one caller: its message takes a slot and a thread. A caller past the limit is told to ask again.
fn admit(stream: UnixStream, keeper: &Arc<Keeper>, handle: fn(&Keeper, &UnixStream)) {
    let Some(slot) = keeper.slots.take() else {
        turn_away(&stream, keeper.limits.inflight);
        return;
    };
    let keeper = Arc::clone(keeper);
    let _ = thread::Builder::new()
        .name("code-keeper-question".to_owned())
        .spawn(move || {
            // The slot is given back when this message ends, or when the thread is not started.
            let _slot = slot;
            handle(&keeper, &stream);
        });
}

/// Ends the service. The questions in flight are asked to stop, and each new question is refused
/// with a draining refusal. The controls `status` and `stop` are still answered on the same socket,
/// and the keeper keeps accepting callers until every provider's cleanup is verified. Only then are
/// the runtime markers removed by the caller of this function.
///
/// This does not bound the exit for cleanup that never settles: there is no hard-deadline exit and
/// no kill, because no owner has been verified to receive either. The process test that pins this
/// is a Linux fixture; it shows the retained owner on Linux and says nothing about a bounded exit.
fn drain(listener: &UnixListener, keeper: &Arc<Keeper>) {
    keeper.draining.store(true, Ordering::SeqCst);
    thread::scope(|scope| {
        let settling = scope.spawn(|| settle(keeper));
        while !settling.is_finished() {
            if let Ok((stream, _)) = listener.accept() {
                admit(stream, keeper, answer_draining);
            }
            thread::sleep(POLL);
        }
    });
}

/// Stops the servers again and again until every one is reaped and no caller is in flight. The
/// questions in flight get `DRAIN` to end first; a stop that cannot settle yet is observed again.
fn settle(keeper: &Keeper) {
    let budget = Budget::after(DRAIN);
    while !keeper.slots.idle_for(Duration::ZERO) && !budget.left().is_zero() {
        thread::sleep(POLL);
    }
    loop {
        let ended = keeper.servers.stop(None, Budget::after(SETTLE_BOUND));
        let reaped = ended
            .iter()
            .all(|(_, settlement)| matches!(settlement, Settlement::Reaped));
        if reaped && keeper.slots.idle_for(Duration::ZERO) {
            return;
        }
        thread::sleep(POLL);
    }
}

#[test]
fn a_queued_caller_makes_the_listener_ready_until_accept() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("listen");
    let listener = UnixListener::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    assert_eq!(wait_for_caller(&listener, Duration::ZERO), Ok(0));
    let _caller = UnixStream::connect(&path).unwrap();
    assert_eq!(wait_for_caller(&listener, Duration::ZERO), Ok(1));
    let _accepted = listener.accept().unwrap();
    assert_eq!(wait_for_caller(&listener, Duration::ZERO), Ok(0));
}
