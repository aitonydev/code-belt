use super::super::{send_signal, wait_for_server_child};
use crate::asking::path_with_tsrs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// `code-belt refs <target>` in `root`, with the pinned server on the search path, or with a
/// search path that has no server.
pub(super) fn ask<'a>(
    root: &'a Path,
    operation: &'a str,
    target: &'a str,
    with_server: bool,
) -> impl Fn(Command) -> Output + 'a {
    move |mut command| {
        let path = if with_server {
            path_with_tsrs()
        } else {
            "/usr/bin:/bin".into()
        };
        command
            .args([operation, target, "--workspace"])
            .arg(root)
            .env("PATH", path)
            .env("CODE_BELT_SESSIONS", "call")
            .output()
            .expect("run code")
    }
}

/// `code-belt refs` on a question that takes long enough, interrupted once its server runs.
pub(super) fn interrupted<'a>(root: &'a Path, operation: &'a str, target: &'a str) -> impl Fn(Command) -> Output + 'a {
    move |mut command| {
        let process = command
            .args([operation, target, "--workspace"])
            .arg(root)
            .env("PATH", path_with_tsrs())
            .env("CODE_BELT_SESSIONS", "call")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start code");
        wait_for_server_child(process.id());
        send_signal(process.id(), rustix::process::Signal::INT);
        process
            .wait_with_output()
            .expect("wait after the interrupt")
    }
}

pub(super) fn describe_without_programs(empty: &Path, args: &[&str]) -> String {
    let output = crate::asking::command()
        .arg("describe")
        .args(args)
        .env("PATH", empty)
        .env("XDG_DATA_HOME", empty)
        .env_remove("CODE_BELT_BASEDPYRIGHT_DIR")
        .env_remove("CODE_BELT_SVELTE_SERVER_DIR")
        .env_remove("CODE_BELT_VUE_SERVER_DIR")
        .env_remove("CODE_BELT_ANGULAR_SERVER_DIR")
        .env_remove("CODE_BELT_COMPONENTS_DIR")
        .output()
        .expect("run describe");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).expect("text")
}
