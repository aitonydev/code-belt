//! `code-belt keep`, the keeper of kept sessions, is a command of the one command line like every
//! other: `--help` prints help and ends 0, and an option it does not know ends 64, both before a
//! keeper starts. The built executable runs here, in a keeper folder of the test's own.

use std::path::Path;
use std::process::{Child, Output, Stdio};
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// How long a call that must end at once may run before the test calls it a keeper.
const BOUND: Duration = Duration::from_secs(10);

/// One `code-belt keep` with `arguments` and a keeper folder of its own. A call that has not ended
/// within [`BOUND`] is a keeper that started: it is killed, and `None` stands for it.
fn keep(folder: &Path, arguments: &[&str]) -> Option<Output> {
    let mut child: Child = crate::asking::command()
        .arg("keep")
        .args(arguments)
        .env("CODE_BELT_KEEPER_DIR", folder)
        .env("CODE_BELT_KEEPER_IDLE_SECONDS", "60")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start code-belt keep");
    let started = Instant::now();
    while started.elapsed() < BOUND {
        if child.try_wait().expect("wait for code-belt keep").is_some() {
            return Some(
                child
                    .wait_with_output()
                    .expect("the output of code-belt keep"),
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().expect("kill the keeper that started");
    child.wait().expect("collect the keeper");
    None
}

/// What the keeper folder holds: nothing, when no keeper ever started in it.
fn left_in(folder: &TempDir) -> Vec<String> {
    std::fs::read_dir(folder.path())
        .expect("the keeper folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
#[cfg(target_os = "linux")]
fn a_refused_pid_publication_preserves_the_destination_and_cleans_up_the_temporary_file() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .expect("private keeper folder");
    let marker = folder.path().join("keeper.pid");
    std::fs::create_dir(&marker).expect("directory instead of a PID file");
    let output = keep(folder.path(), &[]).expect("the keeper must reject the directory");
    assert!(!output.status.success(), "{output:?}");
    assert!(marker.is_dir());
    assert!(
        folder.path().join("keeper.unit").is_file(),
        "keeper reached the owned scope"
    );
    assert!(
        left_in(&folder)
            .iter()
            .all(|name| matches!(name.as_str(), "keeper.pid" | "keeper.unit" | "keeper.sock"))
    );
}

#[test]
fn keep_help_prints_help_and_ends_0_and_starts_no_keeper() {
    let folder = tempfile::tempdir().expect("a keeper folder");
    let output = keep(folder.path(), &["--help"])
        .expect("`code-belt keep --help` ended within the bound; it started the keeper instead");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("Usage: code-belt keep"), "{help}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(left_in(&folder), Vec::<String>::new(), "a keeper started");
}

#[test]
fn keep_with_an_option_it_does_not_know_ends_64_and_starts_no_keeper() {
    let folder = tempfile::tempdir().expect("a keeper folder");
    let output = keep(folder.path(), &["--nonsense"])
        .expect("`code-belt keep --nonsense` ended within the bound; it started the keeper instead");
    assert_eq!(output.status.code(), Some(64), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--nonsense"),
        "{output:?}"
    );
    assert_eq!(left_in(&folder), Vec::<String>::new(), "a keeper started");
}

#[cfg(not(target_os = "linux"))]
#[test]
fn a_keeper_without_a_native_unit_backend_holds_itself_and_answers() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().expect("workspace");
    std::fs::write(root.path().join("main.ts"), "export const value = 1;\n").expect("source");
    let folder = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .expect("private runtime");
    let output = crate::asking::command()
        .args([
            "refs",
            "main.ts#value",
            "--sessions",
            "kept",
            "--json",
            "--workspace",
        ])
        .arg(root.path())
        .env("CODE_BELT_KEEPER_DIR", folder.path())
        .env("CODE_BELT_KEEPER_IDLE_SECONDS", "1")
        .output()
        .expect("ask for a kept session");
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).expect("an answer");
    assert_eq!(answer["kind"], "answered", "{answer}");
}

#[cfg(target_os = "linux")]
pub(super) fn assert_keeper_refusal(output: &Output, reason: &str) {
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).expect("typed refusal");
    assert_eq!(answer["kind"], "refused", "{answer}");
    assert_eq!(answer["refusal"]["kind"], "provider_failed", "{answer}");
    assert!(
        answer["refusal"]["detail"]
            .as_str()
            .is_some_and(|detail| detail.contains(reason)),
        "{answer}"
    );
    assert_eq!(
        output.status.code(),
        Some(i32::from(ait_core::exit_code(
            ait_core::OutcomeKind::Refused
        ))),
        "{output:?}"
    );
}
