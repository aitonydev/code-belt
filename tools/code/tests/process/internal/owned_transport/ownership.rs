use super::support::{WAIT, folder, transport};
use crate::session::owned_transport::SessionStartFailure;
use ait_process::Settlement;
use std::time::Instant;

#[test]
fn failed_initialization_transfers_the_started_owner() {
    let root = folder();
    let transport = transport(root.path(), "exec /bin/sleep 30");
    let child = transport.id();
    let failure = transport.failed_initialization("initialize failed".to_owned());
    let SessionStartFailure::Started { detail, ending: Settlement::Stopped { .. }, mut owner } = failure else {
        panic!("a started child remains attached to the initialization error");
    };
    assert_eq!(detail, "initialize failed");
    assert_eq!(owner.id(), child);
    assert!(
        owner
            .observe_cleanup_until(Instant::now() + WAIT)
            .expect("observe cleanup on the transferred owner")
            .is_some()
    );
}

#[test]
#[cfg(target_os = "linux")]
fn an_unsettled_end_transfers_its_owner_for_later_cleanup_observation() {
    use super::support::await_file;
    use crate::session::Budget;
    use crate::session::owned_transport::SessionEnd;
    use std::time::Duration;

    let root = folder();
    let transport = transport(
        root.path(),
        r#"/usr/bin/python3 -c 'import os,time
pid=os.fork()
if pid:
    while not os.path.exists("ready"):
        time.sleep(.01)
    os._exit(7)
os.setsid()
open("ready","w").close()
until=time.monotonic()+5
while time.monotonic()<until and not os.path.exists("release"):
    time.sleep(.01)
open("done","w").close()'"#,
    );
    await_file(&root.path().join("ready"));
    let child = transport.id();
    let ending = transport.end(Budget::after(Duration::from_millis(100)));
    std::fs::write(root.path().join("release"), b"").expect("release the escaped pipe holder");
    await_file(&root.path().join("done"));

    let SessionEnd::Unsettled { ending, mut owner } = ending else {
        panic!("the escaped pipe holder keeps cleanup unsettled initially");
    };
    assert!(matches!(ending, Settlement::Unsettled { pid, .. } if pid == child));
    assert_eq!(
        owner.id(),
        child,
        "the exact started child remains with the ending"
    );
    assert!(
        owner
            .observe_cleanup_until(Instant::now() + WAIT)
            .expect("observe cleanup with the transferred owner")
            .is_some()
    );
}
