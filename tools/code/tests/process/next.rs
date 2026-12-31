//! Execute the next call: its named missing fact must appear in the resulting answer.
use crate::asking::{code, path_with_tsrs};
use crate::keys::workspace;
use serde_json::{Value, json};
use std::io::Write as _;
use std::process::Stdio;

#[test]
fn the_next_of_refs_and_uses_obtains_the_declaration_body_it_names() {
    const SOURCE: &str = "export function target(): number {\n  return 1731;\n}\n";
    let root = workspace(&[("src/main.ts", SOURCE)], true);
    for operation in ["refs", "uses"] {
        let output = code(root.path(), &[operation, "src/main.ts#target", "--json"]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let outcome: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(
            !outcome.to_string().contains("return 1731;"),
            "the body must be absent before the next call"
        );
        let next = &outcome["value"]["next"];
        assert_eq!(
            next["gap"],
            "the full source of the selected declarations is not included in this answer"
        );
        assert_eq!(
            next["command"],
            json!(["code-belt", "show", "--request", "-", "--json"])
        );
        let args: Vec<&str> = next["command"]
            .as_array()
            .unwrap()
            .iter()
            .skip(1)
            .map(|arg| arg.as_str().unwrap())
            .collect();
        let mut child = crate::asking::command()
            .args(args)
            .current_dir(root.path())
            .env("PATH", path_with_tsrs())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{}", next["request"]).unwrap();
        let shown = child.wait_with_output().unwrap();
        assert_eq!(shown.status.code(), Some(0), "{shown:?}");
        let shown: Value = serde_json::from_slice(&shown.stdout).unwrap();
        let source = shown["value"]["symbol"]["declarations"][0]["source"]
            .as_str()
            .unwrap();
        assert_eq!(source.trim_end(), SOURCE.trim_end());
        let text = code(root.path(), &[operation, "src/main.ts#target"]);
        let text = String::from_utf8(text.stdout).unwrap();
        assert!(text.contains(next["gap"].as_str().unwrap()));
        // The text spells the same call as one command, which answers with the same source.
        let spelled = text
            .lines()
            .find_map(|line| line.strip_prefix("next: "))
            .and_then(|line| line.split("  (").next())
            .expect("the next command in the text");
        let words: Vec<&str> = spelled.split(' ').skip(1).collect();
        let again = code(root.path(), &[words.as_slice(), &["--json"]].concat());
        assert_eq!(again.status.code(), Some(0), "{spelled}: {again:?}");
        let again: Value = serde_json::from_slice(&again.stdout).unwrap();
        assert_eq!(again["value"], shown["value"], "{spelled}");
    }
}
