//! Unix-only gaps: a folder and a file that cannot be read, and a link that leaves the workspace.

use super::*;
use crate::pinned::pinned_fallow;

/// Takes the permissions of a path away, and gives them back when the test ends, so that the
/// temporary folder can be removed.
#[cfg(unix)]
pub(super) struct Locked {
    path: PathBuf,
    mode: u32,
}

#[cfg(unix)]
impl Locked {
    pub(super) fn new(path: PathBuf) -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path)
            .expect("the path exists")
            .permissions()
            .mode();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).expect("take the permissions away");
        Self { path, mode }
    }
}

#[cfg(unix)]
impl Drop for Locked {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(self.mode));
    }
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_keeps_can_delete_from_yes() {
    let root = workspace(
        &[
            (
                "src/store.ts",
                "export function lockedTop(): number {\n  return 1;\n}\n",
            ),
            (
                "src/locked/use.ts",
                "import { lockedTop } from '../store';\nexport const got = lockedTop();\n",
            ),
        ],
        true,
    );
    let _locked = Locked::new(root.path().join("src/locked"));
    assert!(
        std::fs::read_dir(root.path().join("src/locked")).is_err(),
        "the test process must not be able to read the folder"
    );
    // The only use is in the folder. The first build said yes, with no gap.
    let target = "src/store.ts#lockedTop";
    let answer = incomplete(root.path(), target);
    assert_eq!(
        answer["coverage"]["gaps"],
        json!([{
            "kind": "unreadable_folder",
            "folder": "src/locked",
            "reason": "Permission denied (os error 13)",
        }])
    );
    let in_text = code(root.path(), &["can-delete", target]);
    assert_eq!(in_text.status.code(), Some(2));
    let in_text = stdout(&in_text);
    assert_eq!(
        in_text.lines().next(),
        Some("neither: no reference to lockedTop was found; it can go if no evidence gap below is a use of it")
    );
    assert!(
        in_text.contains("\nevidence gaps:\n  the folder src/locked could not be read: Permission denied (os error 13)\n"),
        "{in_text}"
    );
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_and_a_link_that_leaves_the_workspace_are_gaps() {
    let root = make_fixture("typescript");
    let source = root.path().join("packages/app/src");
    std::os::unix::fs::symlink("missing-target.ts", source.join("blocked.ts")).expect("a link to nothing");
    std::os::unix::fs::symlink("/etc/hosts", source.join("outside.ts")).expect("a link that leaves the workspace");
    std::fs::write(
        source.join("denied.ts"),
        "export const use = deadExport();\n",
    )
    .expect("a source file");
    let _locked = Locked::new(source.join("denied.ts"));
    assert!(
        std::fs::read(source.join("denied.ts")).is_err(),
        "the test process must not be able to read the file"
    );

    let target = "packages/core/src/unused.ts#deadExport";
    let answer = incomplete(root.path(), target);
    let unreadable = |file: &str, reason: &str| json!({ "kind": "unreadable_file", "file": file, "reason": reason });
    assert_eq!(
        answer["coverage"]["gaps"],
        json!([
            unreadable(
                "packages/app/src/blocked.ts",
                "the symbolic link leads to nothing that can be read: No such file or directory (os error 2)"
            ),
            unreadable(
                "packages/app/src/denied.ts",
                "Permission denied (os error 13)"
            ),
            unreadable(
                "packages/app/src/outside.ts",
                "the symbolic link leads outside the workspace"
            ),
            // Fallow reads the same folder, cannot read the denied file, and says it analysed less.
            {
                "kind": "evidence_source_unavailable",
                "source": "convention_source",
                "program": format!("{} (source-read-failure: Could not read source 'packages/app/src/denied.ts' (Permission denied (os error 13)). Restore the file or its read permissions, ensure it contains valid UTF-8 text, or add 'packages/app/src/denied.ts' to ignorePatterns.)", pinned_fallow()),
                "install": "fix the cause that the program names, then ask again"
            },
        ])
    );
    let in_text = code(root.path(), &["can-delete", target]);
    assert_eq!(in_text.status.code(), Some(2));
    assert!(stdout(&in_text).starts_with("neither: "));
}
