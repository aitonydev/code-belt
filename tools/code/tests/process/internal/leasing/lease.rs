use crate::provider::{LOAD_BOUND, Language};
use crate::question::ending::Ending;
use crate::{Admission, Code, SessionPolicy};
use std::process::Command;

/// The case that the child runs, from the environment of the parent.
const CASE: &str = "CODE_BELT_LEASE_CASE";

/// The child: one lease of `tsrs`, stopped or not, printed as its ending.
fn lease_as_the_case_says(case: &str) {
    let workspace = tempfile::tempdir().expect("a workspace");
    let code = Code::open(&Admission { workspace: workspace.path().to_path_buf(), sessions: SessionPolicy::Call })
        .expect("the workspace opens");
    let stopped = case == "stopped";
    let outcome = match code.lease(Language::TypeScript, LOAD_BOUND, &|| stopped) {
        Ok(_) => "started",
        Err(Ending::Cancelled) => "cancelled",
        Err(Ending::Unavailable(_)) => "unavailable",
        Err(Ending::Refused(_)) => "refused",
    };
    println!("LEASE {outcome}");
}

/// The parent: runs the child for `case` with a search path that holds no `tsrs`, and returns the
/// line of outcome that the child printed.
fn run_child(case: &str) -> String {
    let empty = tempfile::tempdir().expect("an empty search path");
    let output = Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "--exact",
            "question::leasing::process::lease::a_stopped_question_starts_no_server",
            "--nocapture",
        ])
        .env(CASE, case)
        .env("PATH", empty.path())
        .output()
        .expect("run the child");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn a_stopped_question_starts_no_server() {
    if let Ok(case) = std::env::var(CASE) {
        lease_as_the_case_says(&case);
        return;
    }
    let stopped = run_child("stopped");
    assert!(stopped.contains("LEASE cancelled"), "{stopped}");
    // Control: the same lease, not stopped, reaches the look-up and finds no server.
    let running = run_child("running");
    assert!(running.contains("LEASE unavailable"), "{running}");
}
