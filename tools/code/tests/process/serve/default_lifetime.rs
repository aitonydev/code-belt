//! A question that names no lifetime for its language server.

use std::path::Path;
use std::process::Output;

use super::keeper::Keeper;
use super::support::{running_below, two_files};
use crate::asking::path_with_tsrs;

/// `code-belt refs` for `greet` as a person types it, with the keeper folder `folder`.
fn asked(root: &Path, folder: &Path, chosen: Option<&str>) -> Output {
    words(root, folder, chosen, &["refs", "src/greet.ts#greet"])
}

fn words(root: &Path, folder: &Path, chosen: Option<&str>, words: &[&str]) -> Output {
    let mut command = crate::asking::command();
    command
        .args(words)
        .args(["--json", "--workspace"])
        .arg(root)
        .env("PATH", path_with_tsrs())
        .env("CODE_BELT_KEEPER_DIR", folder)
        .env("CODE_BELT_KEEPER_IDLE_SECONDS", "60")
        .env_remove("CODE_BELT_SESSIONS");
    if let Some(lifetime) = chosen {
        command.env("CODE_BELT_SESSIONS", lifetime);
    }
    command.output().expect("ask without a lifetime")
}

#[test]
fn a_question_without_a_lifetime_keeps_its_server_and_code_sessions_turns_that_off() {
    let root = two_files();
    let keeper = Keeper::new("1");
    let alone = asked(root.path(), keeper.folder(), Some("call"));
    assert_eq!(alone.status.code(), Some(0), "{alone:?}");
    assert!(!keeper.folder().join("keeper.pid").exists());

    let first = asked(root.path(), keeper.folder(), None);
    assert_eq!(first.status.code(), Some(0), "{first:?}");
    let providers = running_below(keeper.pid());
    assert_eq!(providers.len(), 1, "one kept language provider");
    let second = asked(root.path(), keeper.folder(), None);
    assert_eq!(running_below(keeper.pid()), providers);
    assert_eq!(first.stdout, alone.stdout);
    assert_eq!(second.stdout, alone.stdout);

    let unknown = asked(root.path(), keeper.folder(), Some("forever"));
    assert_eq!(unknown.status.code(), Some(64), "{unknown:?}");
}

/// The keeper refuses a folder that others can write. Only a caller that asked for the kept server
/// is told so.
#[test]
fn a_question_without_a_lifetime_is_answered_when_no_keeper_can_run() {
    use std::os::unix::fs::PermissionsExt;
    let root = two_files();
    let open = tempfile::tempdir().expect("a keeper folder");
    std::fs::set_permissions(open.path(), std::fs::Permissions::from_mode(0o777)).expect("open it to others");
    let answered = asked(root.path(), open.path(), None);
    assert_eq!(answered.status.code(), Some(0), "{answered:?}");
    let refused = asked(root.path(), open.path(), Some("kept"));
    assert_eq!(refused.status.code(), Some(3), "{refused:?}");
}

/// The outline of a Rust file comes from its syntax, so it starts no server, and follows a save.
#[test]
fn show_starts_no_server_and_reads_the_file_as_it_is_now() {
    let root = crate::keys::workspace(
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"shown\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            ),
            ("src/lib.rs", "pub fn first() {}\n"),
        ],
        true,
    );
    let keeper = Keeper::new("1");
    let show = |chosen| {
        let output = words(
            root.path(),
            keeper.folder(),
            chosen,
            &["show", "src/lib.rs"],
        );
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        String::from_utf8(output.stdout).expect("JSON")
    };
    let kept = show(None);
    assert!(!keeper.folder().join("keeper.pid").exists());
    assert_eq!(kept, show(Some("call")));
    std::fs::write(root.path().join("src/lib.rs"), "pub fn second() {}\n").expect("save the file");
    let after = show(None);
    assert!(
        after.contains("fn second") && !after.contains("fn first"),
        "{after}"
    );
}
