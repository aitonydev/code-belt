use std::os::unix::fs::PermissionsExt;
use std::process::Command;

#[test]
fn a_relative_path_entry_cannot_select_an_executable_from_the_workspace() {
    let scene = scene();
    let marker = scene.mark("workspace-executable-ran");
    program(&scene.origin.join("tools/tsrs"), "#!/bin/sh\nexit 0\n");
    program(
        &scene.workspace.join("tools/tsrs"),
        &format!("#!/bin/sh\nprintf ran > '{}'\nexit 0\n", marker.display()),
    );
    let output = scene.ask("tools");
    assert_eq!(output.status.code(), Some(3));
    assert!(!marker.exists(), "Code Belt ran tsrs from the workspace");
}

#[test]
fn a_relative_tsrs_binary_override_cannot_select_an_executable_from_the_workspace() {
    let scene = scene();
    let marker = scene.mark("workspace-override-ran");
    program(
        &scene.origin.join("tools/custom-tsrs"),
        "#!/bin/sh\nexit 0\n",
    );
    program(
        &scene.workspace.join("tools/custom-tsrs"),
        &format!("#!/bin/sh\nprintf ran > '{}'\nexit 0\n", marker.display()),
    );
    let crate_folder = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs this test");
    let pinned_bin = std::path::Path::new(&crate_folder)
        .ancestors()
        .nth(2)
        .expect("the repository root")
        .join("node_modules/.bin");
    let path = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .chain(std::iter::once(pinned_bin))
        .collect::<Vec<_>>();
    let output = scene
        .command(std::env::join_paths(path).unwrap())
        .env("TSRS_BINARY", "tools/custom-tsrs")
        .output()
        .expect("Code Belt starts");
    assert_eq!(output.status.code(), Some(3));
    assert!(
        !marker.exists(),
        "Code Belt let the workspace replace TSRS_BINARY"
    );
}

/// The folder that Code Belt is started in, and a workspace that Code Belt is sent to. A program of a
/// test is a script that writes its mark and ends, so no test here needs a real server: Code Belt
/// refuses with exit code 3 when the program closes its output.
struct Scene {
    root: tempfile::TempDir,
    origin: std::path::PathBuf,
    workspace: std::path::PathBuf,
}

fn scene() -> Scene {
    let root = tempfile::tempdir().expect("a temporary root");
    let origin = root.path().join("origin");
    let workspace = root.path().join("workspace");
    std::fs::create_dir_all(&origin).expect("the folder of the caller");
    std::fs::create_dir_all(workspace.join("src")).expect("the source folder");
    std::fs::write(
        workspace.join("src/target.ts"),
        "export function target() { return 1; }\n",
    )
    .expect("the target source");
    Scene { root, origin, workspace }
}

impl Scene {
    fn mark(&self, name: &str) -> std::path::PathBuf {
        self.root.path().join(name)
    }

    /// Asks one question from the folder of the caller, with this search path.
    fn ask(&self, search_path: impl AsRef<std::ffi::OsStr>) -> std::process::Output {
        self.command(search_path)
            .output()
            .expect("Code Belt starts")
    }

    fn command(&self, search_path: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_code-belt"));
        command
            .env("CODE_BELT_SESSIONS", "call")
            .current_dir(&self.origin)
            .env("PATH", search_path)
            .env_remove("TSRS_BINARY")
            .args([
                "refs",
                "--workspace",
                self.workspace.to_str().expect("workspace path is UTF-8"),
                "src/target.ts#target",
            ]);
        command
    }
}

/// Writes a program for the shell at `path`, with the folders above it.
fn program(path: &std::path::Path, script: &str) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder of a program");
    std::fs::write(path, script).expect("a program");
    let mut permissions = std::fs::metadata(path)
        .expect("the program exists")
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions).expect("make it a program");
}

/// The script of the tsrs package starts with `#!/usr/bin/env node`, so the system looks `node`
/// up in the search path when the script starts, and by then the server is in the workspace.
/// A relative folder of the search path must mean the caller's folder there too.
#[test]
fn a_program_that_the_server_script_names_is_not_taken_from_the_workspace() {
    let scene = scene();
    let of_the_caller = scene.mark("the-program-of-the-caller-ran");
    let of_the_workspace = scene.mark("the-program-of-the-workspace-ran");
    program(
        &scene.origin.join("tools/tsrs"),
        "#!/usr/bin/env launcher\n",
    );
    program(
        &scene.origin.join("tools/launcher"),
        &format!("#!/bin/sh\nprintf ran > '{}'\n", of_the_caller.display()),
    );
    program(
        &scene.workspace.join("tools/launcher"),
        &format!("#!/bin/sh\nprintf ran > '{}'\n", of_the_workspace.display()),
    );

    let output = scene.ask("tools");

    assert_eq!(output.status.code(), Some(3));
    assert!(
        !of_the_workspace.exists(),
        "the script of the server started a program of the workspace"
    );
    assert!(
        of_the_caller.exists(),
        "the script of the server did not start the program beside it in the caller's folder"
    );
}

/// A tool manager puts a link named `tsrs` on the search path, and its one program chooses what
/// to do by the name that it was started with. Code Belt starts the link, not the file behind it.
#[test]
fn a_tsrs_that_is_a_link_is_started_under_its_own_name() {
    let scene = scene();
    let started_as = scene.mark("the-name-it-was-started-with");
    let manager = scene.root.path().join("manager/one-program-for-every-tool");
    program(
        &manager,
        &format!(
            "#!/bin/sh\nprintf '%s' \"${{0##*/}}\" > '{}'\n",
            started_as.display()
        ),
    );
    let shims = scene.root.path().join("shims");
    std::fs::create_dir_all(&shims).expect("the folder of the links");
    std::os::unix::fs::symlink(&manager, shims.join("tsrs")).expect("a link named tsrs");

    let output = scene.ask(&shims);

    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        std::fs::read_to_string(&started_as).expect("the program behind the link ran"),
        "tsrs"
    );
}

/// A folder named `tsrs` in an early folder of the search path is no program. The search goes
/// on to the next folder, as a shell does.
#[test]
fn a_folder_named_tsrs_on_the_search_path_is_passed_over() {
    let scene = scene();
    let ran = scene.mark("the-program-after-the-folder-ran");
    let first = scene.root.path().join("first");
    std::fs::create_dir_all(first.join("tsrs")).expect("a folder named tsrs");
    let second = scene.root.path().join("second");
    program(
        &second.join("tsrs"),
        &format!("#!/bin/sh\nprintf ran > '{}'\n", ran.display()),
    );

    let output = scene.ask(std::env::join_paths([&first, &second]).expect("two folders"));

    assert_eq!(output.status.code(), Some(3));
    assert!(ran.exists(), "the program in the next folder did not start");
}
