use super::pending_child::{PENDING_PROVIDER_ROOT, PENDING_PROVIDER_SCRIPT, process_ended, wait_for, wait_for_process_end};
use super::pending_owner::{refuse_new_start_while_pending, retain_first_provider_owner, start_provider_after_release};
use crate::{Admission, Code, SessionPolicy};
use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::process::Stdio;
use std::time::Duration;

fn provider_admission_as_child(root: &Path) {
    let code = Code::open(&Admission { workspace: root.join("workspace"), sessions: SessionPolicy::Call })
        .expect("the workspace opens");
    let leader = retain_first_provider_owner(&code, root);
    refuse_new_start_while_pending(&code, root, &leader);
    start_provider_after_release(&code, root);
}

fn install_pending_provider(root: &Path) {
    let bin = root.join("bin");
    std::fs::create_dir(&bin).expect("the provider directory");
    std::fs::create_dir(root.join("workspace")).expect("the workspace");
    let provider = bin.join("tsrs");
    std::fs::write(&provider, PENDING_PROVIDER_SCRIPT).expect("write the provider fixture");
    let mut permissions = std::fs::metadata(&provider)
        .expect("read provider permissions")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&provider, permissions).expect("make the provider executable");
}

fn start_provider_admission_test(root: &Path) -> std::process::Child {
    let bin = root.join("bin");
    let search_path =
        std::env::join_paths([bin.as_os_str(), OsStr::new("/usr/bin"), OsStr::new("/bin")]).expect("the provider search path");
    Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "--exact",
            "question::leasing::process::admission::a_provider_start_waits_for_the_exact_pending_child_to_settle",
            "--nocapture",
        ])
        .env(PENDING_PROVIDER_ROOT, root)
        .env("PATH", search_path)
        .env_remove("TSRS_BINARY")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the isolated Code Belt test")
}

/// A real provider start is refused while the same escaped child owns its inherited output pipe.
/// Releasing that child lets Code Belt verify cleanup and then start the next provider.
#[test]
fn a_provider_start_waits_for_the_exact_pending_child_to_settle() {
    if let Some(root) = std::env::var_os(PENDING_PROVIDER_ROOT) {
        provider_admission_as_child(Path::new(&root));
        return;
    }

    let root = tempfile::tempdir().expect("the fixture root");
    install_pending_provider(root.path());
    let child = start_provider_admission_test(root.path());
    let blocked = wait_for(&root.path().join("blocked"), Duration::from_secs(60));
    let escaped = std::fs::read_to_string(root.path().join("ready"))
        .ok()
        .and_then(|pid| pid.trim().parse::<u32>().ok());
    let escaped_alive_before_release = escaped.is_some_and(|pid| !process_ended(pid));
    std::fs::write(root.path().join("release"), b"").expect("release the escaped child");
    let output = child
        .wait_with_output()
        .expect("wait for the Code Belt test");
    assert!(
        blocked,
        "the child did not reach the admission assertion\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.status.success(),
        "the child test failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        escaped_alive_before_release,
        "the unverified child was still alive at the admission refusal"
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join("spawns")).expect("the spawn count"),
        "2"
    );
    assert!(
        !root.path().join("spawned_while_pending").exists(),
        "the provider starts only after the escaped child is gone"
    );
    assert!(
        root.path().join("done").is_file(),
        "the child saw its release"
    );
    let escaped = escaped.expect("the nested test recorded the escaped child pid");
    assert!(
        wait_for_process_end(escaped, Duration::from_secs(2)),
        "the escaped child {escaped} ended after the proof"
    );
}
