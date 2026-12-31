use ait_core::Missing;

use super::cli::*;
use super::support::*;
use crate::executable::Executable;

#[test]
fn a_sound_definition_has_no_fault() {
    assert_eq!(example().faults(), Vec::<String>::new());
}

#[test]
fn the_command_line_is_derived_from_the_bindings_with_the_hosts_own_words() {
    let help = call(&example(), &["example", "--help"], b"");
    assert_eq!((help.exit, help.stderr.as_str()), (0, ""));
    let commands: Vec<&str> = help
        .stdout
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .collect();
    assert_eq!(
        commands,
        [
            "  look      Which records carry this name?",
            "  query     The operations of query",
            "  describe  List the operations of this tool, what each may change, how it can end, and what this machine lacks for each",
            "  help      Print this message or the help of the given subcommand(s)",
        ]
    );
    assert!(help.stdout.starts_with("Answers example questions\n"));
    assert!(help.stdout.contains("\nExit codes:\n  0    answered"));
    let nested = call(
        &example(),
        &["example", "query", "sessions", "--harness", "codex"],
        b"",
    );
    assert_eq!(
        (nested.exit, nested.stdout.as_str()),
        (
            0,
            "{\"kind\":\"answered\",\"value\":2,\"coverage\":{\"population\":2}}"
        )
    );
    let version = call(&example(), &["example", "--version"], b"");
    assert_eq!(version.stdout, "example 1.2.3 (commit 886b585, clean)");
    let described = call(&example(), &["example", "describe", "--json"], b"");
    let value: serde_json::Value = serde_json::from_str(&described.stdout).unwrap();
    let list: serde_json::Value = serde_json::from_str(contract().operations()).unwrap();
    assert_eq!(value["operations"], list["operations"]);
}

/// What this machine lacks for `look`: one thing that a caller gets with one command. `sessions`
/// lacks nothing.
fn lacks_a_key(operation: &str) -> Vec<Missing> {
    (operation == "look")
        .then(|| Missing { what: "the key of an account".to_owned(), get_it_with: "export EXAMPLE_KEY".to_owned() })
        .into_iter()
        .collect()
}

#[test]
fn describe_says_what_the_executable_lacks_and_nothing_when_it_names_nothing() {
    let lacking = |executable: &Executable<'_>, flag: &[&str]| {
        let mut line = vec!["example", "describe"];
        line.extend_from_slice(flag);
        call(executable, &line, b"")
    };
    let told = lacking(&example().lacking(lacks_a_key), &["--json"]);
    let value: serde_json::Value = serde_json::from_str(&told.stdout).unwrap();
    assert_eq!(
        value["lacking"],
        serde_json::json!({
            "look": [{ "what": "the key of an account", "getItWith": "export EXAMPLE_KEY" }],
            "query-sessions": []
        })
    );
    let text = lacking(&example().lacking(lacks_a_key), &[]).stdout;
    assert!(text.contains("1 thing lacking on this machine"), "{text}");
    assert!(
        text.contains("    lacks: the key of an account; get it with: export EXAMPLE_KEY"),
        "{text}"
    );
    let silent: serde_json::Value = serde_json::from_str(&lacking(&example(), &["--json"]).stdout).unwrap();
    assert_eq!(
        silent["lacking"],
        serde_json::json!({ "look": [], "query-sessions": [] })
    );
}
