//! The memory of the keeper: it samples itself and every process below it, and over its ceiling it
//! ends the session that was used longest ago. So memory, and not a count, says how many it holds.

use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process};

use super::POLL;
use crate::question::Servers;
use crate::session::Budget;
use crate::session::launch::{KeeperBound, output_of};

/// How often the keeper samples its memory.
const INTERVAL: Duration = Duration::from_secs(2);

/// The resident memory of one process and of all below it.
#[derive(Debug, Eq, PartialEq)]
struct Resident {
    bytes: u64,
    /// The process below it that holds the most.
    largest: Option<u32>,
}

/// Whether this machine lets the keeper sample its memory. A keeper that cannot must not start.
pub(super) fn observable() -> Result<(), String> {
    sample().map(drop)
}

/// What the keeper stays under, and how it sees that it may not.
pub(super) struct Watch {
    ceiling: NonZeroU64,
    /// The file where the kernel keeps the memory of the keeper's scope.
    scope: Option<PathBuf>,
}

/// A scope kills the whole keeper at its ceiling, so the keeper gives a session up well before that.
pub(super) fn watched(bound: &KeeperBound) -> Option<Watch> {
    match bound {
        KeeperBound::Own(ceiling) => Some(Watch { ceiling: *ceiling, scope: None }),
        KeeperBound::Scope(ceiling) => Some(Watch {
            ceiling: NonZeroU64::new(ceiling.get() / 100 * 85)?,
            scope: Some(scope_file(&fs::read_to_string("/proc/self/cgroup").ok()?)?),
        }),
    }
}

/// The memory file of the control group that `/proc/self/cgroup` names.
fn scope_file(groups: &str) -> Option<PathBuf> {
    let group = groups.lines().find_map(|line| line.strip_prefix("0::/"))?;
    Some(
        Path::new("/sys/fs/cgroup")
            .join(group)
            .join("memory.current"),
    )
}

impl Watch {
    /// Whether the memory may be over the ceiling, which only a sample of the processes decides: the
    /// figure of a scope counts files that the kernel can drop.
    fn may_be_over(&self) -> bool {
        self.scope
            .as_ref()
            .and_then(|file| fs::read_to_string(file).ok()?.trim().parse::<u64>().ok())
            .is_none_or(|bytes| bytes > self.ceiling.get())
    }
}

/// Holds the keeper under its ceiling until `ended`.
pub(super) fn watch(servers: &Servers, watch: &Watch, ended: &AtomicBool) {
    let mut next = Budget::after(INTERVAL);
    while !ended.load(Ordering::SeqCst) {
        thread::sleep(POLL);
        if next.left().is_zero() {
            if watch.may_be_over() {
                hold(servers, watch.ceiling);
            }
            next = Budget::after(INTERVAL);
        }
    }
}

/// A server in use cannot be given up, so its process is killed, and its question reads the loss.
fn hold(servers: &Servers, ceiling: NonZeroU64) {
    let Ok(resident) = sample() else {
        return;
    };
    if resident.bytes <= ceiling.get() || servers.end_least_used() {
        return;
    }
    let largest = resident
        .largest
        .and_then(|pid| Pid::from_raw(i32::try_from(pid).ok()?));
    if let Some(pid) = largest {
        let _ = kill_process(pid, Signal::KILL);
    }
}

fn sample() -> Result<Resident, String> {
    let listing = output_of("/bin/ps", &["-axo", "pid=,ppid=,rss=,comm="])?;
    below(&listing, std::process::id()).ok_or_else(|| "/bin/ps did not list the keeper".to_owned())
}

/// Reads lines of a process, its parent, its resident kibibytes and its program. The listing itself
/// has ended by now, so it is left out. Nothing when `root` is not listed.
fn below(listing: &str, root: u32) -> Option<Resident> {
    let mut children: BTreeMap<u32, Vec<(u32, u64)>> = BTreeMap::new();
    let mut own = None;
    for line in listing.lines().filter(|line| !line.ends_with("ps")) {
        let mut numbers = line
            .split_whitespace()
            .map_while(|word| word.parse::<u64>().ok());
        let (Some(pid), Some(parent), Some(kibibytes)) = (numbers.next(), numbers.next(), numbers.next()) else {
            continue;
        };
        let (pid, parent) = (u32::try_from(pid).ok()?, u32::try_from(parent).ok()?);
        own = own.or_else(|| (pid == root).then_some(kibibytes));
        children.entry(parent).or_default().push((pid, kibibytes));
    }
    let mut total = own?;
    let mut largest: Option<(u32, u64)> = None;
    let mut open = vec![root];
    while let Some(parent) = open.pop() {
        // Removed once read, so a listing with a cycle ends.
        for (pid, kibibytes) in children.remove(&parent).unwrap_or_default() {
            total = total.saturating_add(kibibytes);
            largest = largest
                .into_iter()
                .chain([(pid, kibibytes)])
                .max_by_key(|(_, held)| *held);
            open.push(pid);
        }
    }
    Some(Resident { bytes: total.saturating_mul(1024), largest: largest.map(|(pid, _)| pid) })
}

#[cfg(test)]
mod tests {
    use super::{Resident, below, scope_file};

    #[test]
    fn the_memory_of_a_keeper_is_its_own_and_that_of_every_process_below_it() {
        let listing =
            "  1 0 900 /sbin/init\n 10 1 5 code\n 11 10 40 node\n 12 11 70 tsrs\n 13 10 90 /bin/ps\n 20 1 800 other\n";
        assert_eq!(
            below(listing, 10),
            Some(Resident { bytes: 115 * 1024, largest: Some(12) })
        );
        assert_eq!(
            below(listing, 12),
            Some(Resident { bytes: 70 * 1024, largest: None })
        );
        assert_eq!(below(listing, 99), None);
    }

    #[test]
    fn the_scope_is_the_unified_group_of_the_keeper() {
        let named = |groups| scope_file(groups).map(|file| file.display().to_string());
        assert_eq!(
            named("4:cpu:/other\n0::/user.slice/keeper.scope\n").as_deref(),
            Some("/sys/fs/cgroup/user.slice/keeper.scope/memory.current")
        );
        assert_eq!(named("4:memory:/older\n"), None);
    }
}
