//! Questions that run while the test watches them: a long question, a changing file and the tsrs script.

use super::*;

/// Code Belt starts the native program of the tsrs package itself, and not the script for Node
/// that the search path holds. The script reads the variable `TSRS_BINARY`. With the variable
/// set, Code Belt runs the script, so that the variable means the same with Code Belt as without.
#[test]
fn the_variable_of_the_tsrs_script_keeps_its_meaning() {
    let root = workspace(&[("src/kept.ts", "export const kept = 1;\n")], true);
    let ask = |program: &Path| {
        crate::asking::command()
            .args(["refs", "src/kept.ts#kept", "--json", "--workspace"])
            .arg(root.path())
            .env("PATH", path_with_tsrs())
            .env("TSRS_BINARY", program)
            .output()
            .expect("run code")
    };
    // The script refuses a program that is not there, so no server starts.
    let output = ask(&root.path().join("no-such-program"));
    assert_eq!(output.status.code(), Some(3), "{}", stdout(&output));
    let refused: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(refused["refusal"]["kind"], "provider_failed");
    assert!(
        text(&refused["refusal"]["detail"]).starts_with("tsrs did not start: "),
        "{refused}"
    );
    // The script runs the program that the variable names.
    let native = workspace_root().join("node_modules/@tsrs/linux-x64-gnu/tsrs");
    if native.is_file() {
        let output = ask(&native);
        assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    }
}

/// A question that takes long enough to change a file or to send a signal while it runs.
#[cfg(target_os = "linux")]
pub(super) fn start_a_long_question(root: &Path) -> std::process::Child {
    crate::asking::command()
        .args(["refs", "packages/core/src/named.ts#greet", "--json"])
        .arg("--workspace")
        .arg(root)
        .env("PATH", path_with_tsrs())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start code")
}

#[cfg(target_os = "linux")]
pub(super) fn with_many_uses(root: &Path) {
    let many_uses = std::iter::repeat_n("greet()", 800)
        .collect::<Vec<_>>()
        .join(" + ");
    std::fs::write(
        root.join("packages/app/src/many-uses.ts"),
        format!("export const manyUses = {many_uses};\n"),
    )
    .expect("a source file with many uses");
}

#[cfg(target_os = "linux")]
#[test]
fn a_use_that_is_saved_while_the_answer_is_built_is_in_the_answer() {
    use std::io::Write as _;

    let root = make_fixture("typescript");
    with_many_uses(root.path());
    let process = start_a_long_question(root.path());
    // The server starts after the first snapshot.
    wait_for_server_child(process.id());
    std::fs::OpenOptions::new()
        .append(true)
        .open(root.path().join("packages/core/src/named.ts"))
        .and_then(|mut file| writeln!(file, "export const late = greet();"))
        .expect("change a candidate after the first snapshot");
    let output = process.wait_with_output().expect("wait for the outcome");
    // The fixture has gaps of its own, so its answer is incomplete.
    assert_eq!(output.status.code(), Some(2), "{}", stdout(&output));
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    let lines = answer["value"]["references"]
        .as_array()
        .expect("references");
    let late = lines
        .iter()
        .filter(|line| line["lineText"] == "export const late = greet();");
    assert_eq!(late.count(), 1, "{answer}");
}
