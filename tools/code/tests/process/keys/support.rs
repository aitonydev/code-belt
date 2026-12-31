//! The fixtures and workspaces of the `keys` tests, and the outcome readers that every test uses.

use super::*;

/// A fixture made real, by the four steps of `tools/code/tests/fixtures/README.md`.
pub(crate) fn make_fixture(name: &str) -> TempDir {
    let root = tempfile::tempdir().expect("a temporary folder");
    let fixture = workspace_root()
        .join("tools/code/tests/fixtures")
        .join(name);
    copy_fixture(&fixture, root.path()).expect("copy the fixture");
    if name == "typescript" {
        std::fs::rename(
            root.path().join("gitignore.txt"),
            root.path().join(".gitignore"),
        )
        .expect("the ignore file of the fixture");
        let link = root.path().join("node_modules/@fix/core");
        std::fs::create_dir_all(link.parent().expect("the folder of the link")).expect("node_modules");
        std::os::unix::fs::symlink("../../packages/core", link).expect("the workspace link");
    }
    initialize_git(root.path());
    root
}

fn copy_fixture(source: &Path, destination: &Path) -> std::io::Result<()> {
    for item in std::fs::read_dir(source)? {
        let item = item?;
        let name = item.file_name();
        if matches!(
            name.to_str(),
            Some("spec.json" | "key.json" | "TRUTH.json" | "approved-answer.txt")
        ) {
            continue;
        }
        let target = destination.join(&name);
        let kind = item.file_type()?;
        if kind.is_dir() {
            std::fs::create_dir_all(&target)?;
            copy_fixture(&item.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(item.path(), target)?;
        }
    }
    Ok(())
}

/// A small workspace: the files as they are given, and a project that owns `src`. Its packages are
/// installed, as a project's are before anyone asks a question of it: Fallow reads the installed
/// packages, and without them its answer is a gap of every TypeScript verdict.
pub(crate) fn workspace(files: &[(&str, &str)], with_git: bool) -> TempDir {
    let root = tempfile::tempdir().expect("a temporary folder");
    let project = r#"{ "compilerOptions": { "strict": true, "target": "es2022", "module": "esnext", "moduleResolution": "bundler", "noEmit": true }, "include": ["src"] }"#;
    for (path, text) in files.iter().chain(&[("tsconfig.json", project)]) {
        let file = root.path().join(path);
        std::fs::create_dir_all(file.parent().expect("the folder of a file")).expect("a folder of the workspace");
        std::fs::write(file, text).expect("a file of the workspace");
    }
    std::fs::create_dir_all(root.path().join("node_modules")).expect("installed packages");
    if with_git {
        initialize_git(root.path());
    }
    root
}

/// Makes the folder a Git repository with one commit. Inside a commit hook Git sets variables
/// that point a child Git at the commit in progress, so the child starts without them.
fn initialize_git(root: &Path) {
    let run = |arguments: &[&str], without: &[String]| {
        let mut command = Command::new("git");
        command
            .args(arguments)
            .current_dir(root)
            .env("GIT_AUTHOR_NAME", "Code Belt Fixture")
            .env("GIT_AUTHOR_EMAIL", "code-fixture@example.invalid")
            .env("GIT_COMMITTER_NAME", "Code Belt Fixture")
            .env("GIT_COMMITTER_EMAIL", "code-fixture@example.invalid");
        for variable in without {
            command.env_remove(variable);
        }
        let output = command.output().expect("run git");
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    let local: Vec<String> = run(&["rev-parse", "--local-env-vars"], &[])
        .lines()
        .map(str::to_owned)
        .collect();
    run(&["init", "-q"], &local);
    run(&["add", "."], &local);
    run(&["commit", "-qm", "fixture"], &local);
}

pub(super) fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The names of the workspace declarations among the targets of the given outgoing references. A
/// name is the last segment of the declaration's name, as the construct key writes it.
pub(crate) fn workspace_names<'a>(items: impl Iterator<Item = &'a Value>) -> BTreeSet<String> {
    items
        .flat_map(|item| list(&item["targets"]))
        .filter(|target| target["kind"] == "workspace")
        .map(|target| text(list(&target["symbol"]["name"]).last().expect("a name")).to_owned())
        .collect()
}

/// The text of each member of a list of the construct key, read from the field of its entry.
pub(crate) fn key_names(expected: &Value, field: &str) -> BTreeSet<String> {
    expected[field]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|value| text(value).to_owned())
        .collect()
}

/// The symbol of the construct key that has this id.
pub(super) fn key_symbol<'a>(key: &'a Value, id: &str) -> &'a Value {
    list(&key["symbols"])
        .iter()
        .find(|symbol| symbol["id"] == id)
        .expect("the symbol in the key")
}

/// The `file#name` target that names a symbol of the construct key.
pub(super) fn key_target(symbol: &Value) -> String {
    format!("{}#{}", text(&symbol["file"]), text(&symbol["name"]))
}

/// The outcome of a call with `--json`, after its exit code was compared.
pub(super) fn outcome(root: &Path, operation: &str, target: &str, more: &[&str], exit_code: i32) -> Value {
    let mut arguments = vec![operation, target, "--json"];
    arguments.extend(more);
    let output = code(root, &arguments);
    assert_eq!(
        output.status.code(),
        Some(exit_code),
        "code {operation} {target} {more:?}: {}{}",
        stdout(&output),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("one line of JSON on standard output")
}

pub(super) fn read_json(fixture: &str, file: &str) -> Value {
    let path = workspace_root()
        .join("tools/code/tests/fixtures")
        .join(fixture)
        .join(file);
    serde_json::from_slice(&std::fs::read(path).expect("a file of the fixture")).expect("the file is JSON")
}
