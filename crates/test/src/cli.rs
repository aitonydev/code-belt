//! The checks of a built executable against the declarations of its operations: `describe` holds the committed operation list, the version line names the
//! commit, and each declared ending is reached by a real call.
//!
//! Each check starts the executable, so a test that calls one is of the tier process.
//! Each fails its test by panicking, as `assert!` does, and names what differs.
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output};

use ait_core::{EXPECTATION_NOT_MET_EXIT, Operation, OutcomeKind, exit_code};
use serde_json::Value;

/// The standard output of a call that ended with 0, as JSON.
#[expect(
    clippy::panic,
    reason = "a check of this test kit fails a test by panicking, as assert! does"
)]
fn json_of(output: &Output, what: &str) -> Value {
    let text = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&text).unwrap_or_else(|error| {
        panic!(
            "{what} did not print one JSON value ({error}); it ended {:?} with:\n{text}\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

#[expect(
    clippy::panic,
    reason = "a check of this test kit fails a test by panicking, as assert! does"
)]
fn output(command: &mut Command) -> Output {
    command
        .output()
        .unwrap_or_else(|error| panic!("{command:?} did not start: {error}"))
}

/// `binary describe --json` holds the operation list of `operations`, the text of the committed
/// `generated/operations.json` of its contract, and names the same tool.
pub fn assert_describes(binary: impl AsRef<OsStr>, operations: &str) {
    let described = output(Command::new(binary.as_ref()).args(["describe", "--json"]));
    assert_eq!(described.status.code(), Some(0), "{described:?}");
    let described = json_of(&described, "describe --json");
    let committed: Value = serde_json::from_str(operations).unwrap_or_else(|_| Value::String(operations.to_owned()));
    assert_eq!(described.get("tool"), committed.get("tool"));
    assert_eq!(
        described.get("operations"),
        committed.get("operations"),
        "describe --json holds another operation list than the committed operations.json"
    );
}

/// `binary --version` names the commit that git gives for `folder`, the source of the build,
/// and says whether its tree was clean. Where git gives no commit, the line says that none is
/// known.
pub fn assert_version_names_its_commit(binary: impl AsRef<OsStr>, folder: &Path) {
    let version = output(Command::new(binary.as_ref()).arg("--version"));
    assert_eq!(version.status.code(), Some(0), "{version:?}");
    let line = String::from_utf8_lossy(&version.stdout).trim().to_owned();
    let head = output(
        Command::new("git")
            .arg("-C")
            .arg(folder)
            .args(["rev-parse", "HEAD"]),
    );
    if head.status.success() {
        let commit = String::from_utf8_lossy(&head.stdout).trim().to_owned();
        let clean = format!("(commit {commit}, clean)");
        let dirty = format!("(commit {commit}, with changes that no commit holds)");
        assert!(
            line.ends_with(&clean) || line.ends_with(&dirty),
            "the version line {line:?} does not name the commit {commit} and the state of its tree"
        );
    } else {
        assert!(
            line.ends_with("(built without git: no commit is known)"),
            "git gives no commit, and the version line {line:?} does not say that none is known"
        );
    }
}

/// One real call of an operation, for [`assert_endings_reached`].
pub struct Case<'a> {
    name: &'a str,
    call: Box<dyn Fn(Command) -> Output + 'a>,
}

impl std::fmt::Debug for Case<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Case")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl<'a> Case<'a> {
    /// The call with these arguments after the name of the executable, in `folder`.
    #[must_use]
    pub fn new(name: &'a str, folder: &'a Path, arguments: &'a [&'a str]) -> Self {
        Self::with(name, move |mut command| {
            output(command.current_dir(folder).args(arguments))
        })
    }

    /// A call that the test makes itself from the command of the executable, which already
    /// holds `--json`: it adds its arguments, its folder and its environment, sends a signal
    /// while the call runs, or plants a fault first, and returns what the call left.
    #[must_use]
    pub fn with(name: &'a str, call: impl Fn(Command) -> Output + 'a) -> Self {
        Self { name, call: Box::new(call) }
    }
}

/// The kind of ending of one call, read from its JSON, checked against the declaration of `O`
/// and against its exit code.
#[expect(
    clippy::panic,
    reason = "a check of this test kit fails a test by panicking, as assert! does"
)]
fn ending_of<O: Operation>(case: &Case<'_>, output: &Output) -> OutcomeKind {
    let value = json_of(output, case.name);
    let word = value.get("kind").and_then(Value::as_str).unwrap_or("");
    let kind = OutcomeKind::ALL
        .into_iter()
        .find(|kind| kind.as_str() == word)
        .unwrap_or_else(|| panic!("{}: {word:?} is not the kind of an ending", case.name));
    assert!(
        O::ENDINGS.contains(&kind),
        "{}: {} ended {word}, which its declaration does not list",
        case.name,
        O::COMMAND
    );
    let code = output.status.code();
    let met_or_not = kind == OutcomeKind::Answered && code == Some(i32::from(EXPECTATION_NOT_MET_EXIT));
    assert!(
        code == Some(i32::from(exit_code(kind))) || met_or_not,
        "{}: the ending {word} has the exit code {}, and the call ended {code:?}",
        case.name,
        exit_code(kind)
    );
    kind
}

/// Each case is a real call of `binary` that ends with an ending that `O` declares, with the
/// exit code of that ending, and together the cases reach every ending that `O` declares.
///
/// A case that reaches no new ending is allowed: it may hold a second kind of refusal.
pub fn assert_endings_reached<O: Operation>(binary: impl AsRef<OsStr>, cases: &[Case<'_>]) {
    let mut reached = BTreeSet::new();
    for case in cases {
        let mut command = Command::new(binary.as_ref());
        command.arg("--json");
        let output = (case.call)(command);
        reached.insert(ending_of::<O>(case, &output).as_str());
    }
    let unreached: Vec<&str> = O::ENDINGS
        .iter()
        .map(|kind| kind.as_str())
        .filter(|kind| !reached.contains(kind))
        .collect();
    assert!(
        unreached.is_empty(),
        "no case of {} reaches the declared endings {unreached:?}",
        O::COMMAND
    );
}
