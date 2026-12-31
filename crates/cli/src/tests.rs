//! The frame of an executable, exercised without starting a process: the grammar, the two output
//! forms, each exit code, and a real signal.
use std::ffi::OsString;
use std::sync::Arc;

use ait_core::{Missing, Outcome};
use clap::{Parser, Subcommand};

use super::conclusion::Conclusion;
use super::dispatch::conclude;
use super::{Call, Cancellation, Settled, commands, grammar_faults};

type Answer = Outcome<Vec<String>, String, String>;

/// A tool as small as it can be: one operation with a target, and one with a noun.
#[derive(Debug, Parser)]
#[command(
    name = "example",
    version = "1.2.3",
    about = "Answers example questions."
)]
struct Example {
    #[command(subcommand)]
    operation: Operation,
}

#[derive(Debug, Subcommand)]
enum Operation {
    /// What refers to a symbol.
    Refs {
        /// The symbol, as `path#Name`.
        target: String,
        /// The most references that the answer holds.
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Which records exist in a scope.
    Query {
        #[command(subcommand)]
        noun: Noun,
    },
}

#[derive(Debug, Subcommand)]
enum Noun {
    /// Which sessions exist in a scope.
    Sessions {
        /// Read the sessions of this agent tool only.
        #[arg(long)]
        harness: Vec<String>,
    },
}

fn words(outcome: &Answer) -> String {
    format!("the outcome is {}", outcome.kind().as_str())
}

/// Runs one call of the example tool. The tool sees the call and its arguments.
fn example(line: &[&str], tool: impl FnOnce(&Call, Example) -> Settled) -> Conclusion {
    conclude(
        line.iter().map(OsString::from),
        Cancellation::default(),
        None,
        tool,
    )
}

/// Runs a call that ends with this outcome, whatever its arguments are.
fn ending(line: &[&str], outcome: &Answer) -> Conclusion {
    example(line, |call, _| call.settle(outcome, words))
}

/// What the tool saw: whether JSON was asked for, and its arguments.
fn seen(line: &[&str]) -> (bool, String) {
    let mut seen = None;
    let conclusion = example(line, |call, arguments| {
        seen = Some((call.json, format!("{:?}", arguments.operation)));
        call.settle(&Answer::Cancelled {}, words)
    });
    seen.unwrap_or_else(|| panic!("the call did not reach the tool: {conclusion:?}"))
}

#[test]
fn json_is_a_choice_of_the_frame_at_any_place_of_the_command_line() {
    let refs = "Refs { target: \"src/mail.ts#send\", limit: None }".to_owned();
    assert_eq!(
        seen(&["example", "refs", "src/mail.ts#send"]),
        (false, refs.clone())
    );
    let before_and_after: [&[&str]; 3] = [
        &["example", "--json", "refs", "src/mail.ts#send"],
        &["example", "refs", "--json", "src/mail.ts#send"],
        &["example", "refs", "src/mail.ts#send", "--json"],
    ];
    for line in before_and_after {
        assert_eq!(seen(line), (true, refs.clone()), "{line:?}");
    }
    let sessions = "Query { noun: Sessions { harness: [\"codex\"] } }".to_owned();
    let with_a_noun: [&[&str]; 3] = [
        &[
            "example",
            "--json",
            "query",
            "sessions",
            "--harness",
            "codex",
        ],
        &[
            "example",
            "query",
            "--json",
            "sessions",
            "--harness",
            "codex",
        ],
        &["example", "query", "sessions", "--harness=codex", "--json"],
    ];
    for line in with_a_noun {
        assert_eq!(seen(line), (true, sessions.clone()), "{line:?}");
    }
}

#[test]
fn after_a_lone_double_dash_the_word_json_is_an_argument_of_the_tool() {
    assert_eq!(
        seen(&["example", "refs", "--", "--json"]),
        (false, "Refs { target: \"--json\", limit: None }".to_owned())
    );
}

#[test]
fn text_is_the_default_and_json_is_the_wire_form_of_the_contract() {
    let outcome = Answer::settle(vec!["a.ts:3".to_owned()], 2, vec![]);

    assert_eq!(
        ending(&["example", "refs", "a.ts#send"], &outcome),
        Conclusion { stdout: "the outcome is answered".to_owned(), stderr: String::new(), exit: 0 }
    );

    let json = example(&["example", "refs", "a.ts#send", "--json"], |call, _| {
        call.settle(&outcome, |_| {
            panic!("the text form is not written when JSON is asked for")
        })
    });
    assert_eq!(json.exit, 0);
    assert_eq!(json.stderr, "");
    let back: Answer = serde_json::from_str(&json.stdout).expect("the output reads as the contract type");
    assert_eq!(back, outcome);
}

#[test]
fn each_kind_of_outcome_ends_with_its_own_exit_code() {
    let outcomes = [
        (Answer::settle(vec![], 1, vec![]), 0),
        (Answer::settle(vec![], 1, vec!["b.ts".to_owned()]), 2),
        (Answer::Refused { refusal: "ambiguous".to_owned() }, 3),
        (
            Answer::Unavailable { missing: Missing { what: "tsrs".to_owned(), get_it_with: "mise use npm:tsrs".to_owned() } },
            4,
        ),
        (Answer::Cancelled {}, 130),
    ];
    for (outcome, exit) in outcomes {
        assert_eq!(
            ending(&["example", "refs", "a.ts#send"], &outcome).exit,
            exit,
            "{outcome:?}"
        );
    }
}

#[test]
fn a_call_of_several_parts_ends_no_better_than_its_worst() {
    let call = Call::served(Cancellation::default());
    let ended = |outcome: Answer| call.settle(&outcome, |_| String::new());
    let whole = || ended(Answer::settle(vec![], 1, vec![]));
    let refused = ended(Answer::Refused { refusal: "ambiguous".to_owned() });
    let raised = whole().no_better_than(&refused);
    assert_eq!(
        (raised.exit, raised.kind()),
        (3, ait_core::OutcomeKind::Answered)
    );
    assert_eq!(refused.no_better_than(&whole()).exit, 3);
}

#[test]
fn an_expectation_reads_a_complete_answer_as_yes_or_no() {
    let nothing_refers_to_it = |references: &Vec<String>| references.is_empty();
    let line = ["example", "refs", "a.ts#send"];

    let none = Answer::settle(vec![], 4, vec![]);
    let yes = example(&line, |call, _| {
        call.settle_expecting(&none, nothing_refers_to_it, words)
    });
    assert_eq!(yes.exit, 0);

    let some = Answer::settle(vec!["a.ts:3".to_owned()], 4, vec![]);
    let no = example(&line, |call, _| {
        call.settle_expecting(&some, nothing_refers_to_it, words)
    });
    assert_eq!(no.exit, 1);
}

#[test]
fn an_incomplete_answer_says_neither_yes_nor_no() {
    // No reference was found, and one file could not be examined. This must never read as yes.
    let unknown = Answer::settle(vec![], 4, vec!["b.ts: unreadable".to_owned()]);
    let conclusion = example(&["example", "refs", "a.ts#send"], |call, _| {
        call.settle_expecting(
            &unknown,
            |_| panic!("an expectation is not asked about an incomplete answer"),
            words,
        )
    });
    assert_eq!(conclusion.exit, 2);
}

/// A command that is not well formed never reaches the tool. Its message goes to standard error,
/// nothing goes to standard output, and the exit code is 64: never 2, which clap would give and
/// which is the code of an incomplete answer.
#[test]
fn a_command_that_is_not_well_formed_ends_with_64_and_names_what_is_wrong() {
    let never = |_: &Call, _: Example| -> Settled { panic!("the tool must not run") };
    let cases: [(&[&str], &[&str]); 7] = [
        // A wrong operation word, with the word that was meant.
        (&["example", "rfs", "a.ts#send"], &["'rfs'", "'refs'"]),
        (&["example", "refs"], &["<TARGET>"]),
        (
            &["example", "refs", "a.ts#send", "--depth", "2"],
            &["'--depth'"],
        ),
        (
            &["example", "refs", "a.ts#send", "--limit"],
            &["--limit <LIMIT>"],
        ),
        (
            &["example", "refs", "a.ts#send", "--limit", "many"],
            &["'many'", "--limit <LIMIT>"],
        ),
        (&["example", "query"], &["sessions"]),
        (&["example"], &["Usage: example", "refs", "query"]),
    ];
    for (line, named) in cases {
        let conclusion = example(line, never);
        assert_eq!(conclusion.exit, 64, "{line:?}");
        assert_eq!(conclusion.stdout, "", "{line:?}");
        for word in named {
            assert!(
                conclusion.stderr.contains(word),
                "{line:?} does not name {word}: {}",
                conclusion.stderr
            );
        }
    }
    // The option is given twice where one value is meant.
    let twice = example(
        &[
            "example",
            "refs",
            "a.ts#send",
            "--limit",
            "1",
            "--limit",
            "2",
        ],
        never,
    );
    assert_eq!(twice.exit, 64);
    assert!(twice.stderr.contains("--limit <LIMIT>"), "{}", twice.stderr);
}

#[test]
fn help_and_the_version_go_to_standard_output_and_end_with_0() {
    let never = |_: &Call, _: Example| -> Settled { panic!("the tool must not run") };

    let help = example(&["example", "--help"], never);
    assert_eq!(help.exit, 0);
    assert_eq!(help.stderr, "");
    for line in [
        "Answers example questions.",
        "Usage: example [OPTIONS] <COMMAND>",
        "  refs   What refers to a symbol",
        "  query  Which records exist in a scope",
        "      --json     Print the outcome as JSON, in the form of the contract",
    ] {
        assert!(
            help.stdout.contains(line),
            "no line {line:?} in:\n{}",
            help.stdout
        );
    }
    assert!(!help.stdout.contains('\u{1b}'), "help holds no colour code");

    // The help of an operation shows the option of the frame beside its own.
    let refs = example(&["example", "refs", "--help"], never);
    assert_eq!(refs.exit, 0);
    for line in [
        "Usage: example refs [OPTIONS] <TARGET>",
        "  <TARGET>  The symbol, as `path#Name`",
        "      --limit <LIMIT>  The most references that the answer holds",
        "      --json           Print the outcome as JSON, in the form of the contract",
    ] {
        assert!(
            refs.stdout.contains(line),
            "no line {line:?} in:\n{}",
            refs.stdout
        );
    }

    assert_eq!(
        example(&["example", "--version"], never),
        Conclusion { stdout: "example 1.2.3".to_owned(), stderr: String::new(), exit: 0 }
    );
}

#[test]
fn a_signal_to_terminate_sets_the_cancellation_and_the_call_ends_with_130() {
    let cancellation = Cancellation::default();
    signal_hook::flag::register(signal_hook::consts::SIGTERM, Arc::clone(&cancellation.0)).expect("the signal can be watched");
    let conclusion = conclude(
        ["example", "refs", "a.ts#send"].map(OsString::from),
        cancellation,
        None,
        |call: &Call, _: Example| {
            assert!(!call.cancelled().is_cancelled());
            signal_hook::low_level::raise(signal_hook::consts::SIGTERM).expect("the signal is sent");
            assert!(call.cancelled().is_cancelled());
            let outcome = if call.cancelled().is_cancelled() {
                Answer::Cancelled {}
            } else {
                Answer::settle(vec![], 0, vec![])
            };
            call.settle(&outcome, words)
        },
    );
    assert_eq!(conclusion.exit, 130);
}

#[test]
fn a_surface_can_cancel_a_call_without_a_signal() {
    let mut cancelled = false;
    example(&["example", "refs", "a.ts#send"], |call, _| {
        call.cancelled().cancel();
        cancelled = call.cancelled().is_cancelled();
        call.settle(&Answer::Cancelled {}, words)
    });
    assert!(cancelled);
}

#[test]
fn the_commands_of_a_tool_are_its_paths_of_words_down_to_an_operation() {
    assert_eq!(
        commands::<Example>(),
        ["example refs", "example query sessions"]
    );
}

#[test]
fn the_example_tool_keeps_the_one_grammar() {
    assert_eq!(grammar_faults::<Example>(), Vec::<String>::new());
}

// A tool that breaks each rule of the grammar once. These words are no doc comment: a doc
// comment would be the sentence of help that the tool must lack.
#[derive(Debug, Parser)]
#[command(name = "loose")]
struct Loose {
    #[command(subcommand)]
    operation: LooseOperation,
}

#[derive(Debug, Subcommand)]
enum LooseOperation {
    Find {
        /// A short name is a second spelling.
        #[arg(short, long)]
        kind: Option<String>,
        #[arg(long)]
        depth: Option<u32>,
        /// Two words joined by a low line.
        #[arg(long = "max_items")]
        max_items: Option<u32>,
    },
}

#[test]
fn a_tool_that_leaves_the_grammar_gets_one_fault_for_each_place() {
    assert_eq!(
        grammar_faults::<Loose>(),
        [
            "loose find: --max_items is not lower-case words joined by -",
            "loose find: depth has no sentence of help",
            "loose find: kind has a short name",
            "loose find: the command has no sentence of help",
            "loose: the command has no sentence of help",
        ]
    );
}

/// The operation list of the declared example, written by hand as a contract crate makes it.
const LIST: &str = r#"{"tool":"example","operations":[
  {"command":"example refs","destructive":false,"effect":"read","endings":["answered","refused"],"idempotent":true,"key":"refs","openWorld":false,"outcome":"RefsOutcome","previewed":false,"reply":"RefsReply","request":"Refs","summary":"What refers to a symbol."},
  {"command":"example query sessions","destructive":false,"effect":"read","endings":["answered","incomplete"],"idempotent":true,"key":"query-sessions","openWorld":false,"outcome":"QuerySessionsOutcome","previewed":false,"reply":"QuerySessionsReply","request":"QuerySessions","summary":"Which sessions exist in a scope."}
]}"#;

const REFS: &str = "What refers to a symbol.";
const SESSIONS: &str = "Which sessions exist in a scope.";

/// The example tool with its help sentences taken from its declaration, as every tool does.
#[derive(Debug, Parser)]
#[command(name = "example", about = "Answers example questions.")]
struct Declared {
    #[command(subcommand)]
    operation: DeclaredOperation,
}

#[derive(Debug, Subcommand)]
enum DeclaredOperation {
    #[command(about = REFS)]
    Refs {
        /// The symbol, as `path#Name`.
        target: String,
    },
    #[command(about = SESSIONS)]
    CanDelete {
        /// The symbol, as `path#Name`.
        target: String,
    },
    /// Which records exist in a scope.
    Query {
        #[command(subcommand)]
        noun: DeclaredNoun,
    },
}

#[derive(Debug, Subcommand)]
enum DeclaredNoun {
    #[command(about = SESSIONS)]
    Sessions,
}

fn lacks(key: &str) -> Vec<Missing> {
    if key == "refs" {
        vec![Missing {
            what: "the TypeScript language server".to_owned(),
            get_it_with: "bun add -g typescript-language-server".to_owned(),
        }]
    } else {
        Vec::new()
    }
}

fn declared_tool() -> super::Tool {
    super::Tool::new(
        LIST,
        super::Build::new("1.2.3", Some("886b585c0ffee"), Some("false")),
    )
    .reading("example can-delete", "example refs")
    .lacking(lacks)
}

fn declared(line: &[&str], operation: impl FnOnce(&Call, Declared) -> Settled) -> Conclusion {
    conclude(
        line.iter().map(OsString::from),
        Cancellation::default(),
        Some(&declared_tool()),
        operation,
    )
}

fn never(_: &Call, _: Declared) -> Settled {
    panic!("the operation must not run")
}

#[test]
fn describe_holds_the_operation_list_as_the_contract_writes_it_and_what_is_lacking() {
    let answer = declared(&["example", "describe", "--json"], never);
    assert_eq!((answer.exit, answer.stderr.as_str()), (0, ""));
    let value: serde_json::Value = serde_json::from_str(&answer.stdout).expect("JSON");
    assert_eq!(
        value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["lacking", "operations", "readings", "tool", "version"]
    );
    let list: serde_json::Value = serde_json::from_str(LIST).expect("JSON");
    assert_eq!(value["operations"], list["operations"]);
    assert_eq!(
        value["readings"],
        serde_json::json!([
            {"command":"example can-delete", "of":"example refs"}
        ])
    );
    assert_eq!(value["tool"], "example");
    assert_eq!(value["version"], "1.2.3 (commit 886b585c0ffee, clean)");
    assert_eq!(
        value["lacking"],
        serde_json::json!({
            "refs": [{"what": "the TypeScript language server", "getItWith": "bun add -g typescript-language-server"}],
            "query-sessions": [],
        })
    );
    let text = declared(&["example", "describe"], never);
    assert_eq!(
        text.stdout,
        "example 1.2.3 (commit 886b585c0ffee, clean): 2 operations · 1 thing lacking on this machine
each line: command · effect · endings · question
  example refs  read  answered, refused  What refers to a symbol.
    lacks: the TypeScript language server; get it with: bun add -g typescript-language-server
  example query sessions  read  answered, incomplete  Which sessions exist in a scope.
  example can-delete  second reading of example refs"
    );
}

#[test]
fn the_version_line_names_the_commit_and_the_state_of_the_tree() {
    assert_eq!(
        declared(&["example", "--version"], never).stdout,
        "example 1.2.3 (commit 886b585c0ffee, clean)"
    );
    let lines = [
        (
            Some("abc"),
            Some("true"),
            "0.1.0 (commit abc, with changes that no commit holds)",
        ),
        (
            Some("abc"),
            None,
            "0.1.0 (commit abc, the state of its tree unknown)",
        ),
        (None, None, "0.1.0 (built without git: no commit is known)"),
        (
            Some(""),
            Some("false"),
            "0.1.0 (built without git: no commit is known)",
        ),
    ];
    for (commit, dirty, line) in lines {
        assert_eq!(super::Build::new("0.1.0", commit, dirty).line(), line);
    }
}

#[test]
fn a_panic_of_an_operation_ends_unavailable_with_4_and_never_101() {
    let text = declared(&["example", "refs", "a.ts#send"], |_, _| {
        panic!("the index is out of bounds")
    });
    assert_eq!(
        (text.exit, text.stdout.as_str()),
        (
            4,
            "unavailable: example refs stopped at a fault of its own: the index is out of bounds\nget it with: a build of the tool without this fault; report the command line and standard error"
        )
    );
    let json = declared(&["example", "refs", "a.ts#send", "--json"], |_, _| {
        panic!("{} parts", 3)
    });
    assert_eq!(json.exit, 4);
    let value: serde_json::Value = serde_json::from_str(&json.stdout).expect("JSON");
    assert_eq!(value["kind"], "unavailable");
    assert_eq!(
        value["missing"]["what"],
        "example refs stopped at a fault of its own: 3 parts"
    );
    // Without the contract the frame maps a panic the same way.
    assert_eq!(
        example(&["example", "refs", "a.ts#send"], |_, _| panic!("no")).exit,
        4
    );
}

#[test]
fn an_ending_that_the_operation_does_not_declare_is_named_and_keeps_its_exit_code() {
    let incomplete = Answer::settle(vec![], 1, vec!["one file unread".to_owned()]);
    let refs = declared(&["example", "refs", "a.ts#send"], |call, _| {
        call.settle(&incomplete, words)
    });
    assert_eq!(refs.exit, 2);
    assert_eq!(
        refs.stderr,
        "fault of example: example refs ended incomplete, which its declaration does not list (answered, refused)"
    );
    // A second reading is judged by the operation that it reads.
    let reading = declared(&["example", "can-delete", "a.ts#send"], |call, _| {
        call.settle(&Answer::Cancelled {}, words)
    });
    assert_eq!(reading.exit, 130);
    assert!(
        reading.stderr.contains("example refs ended cancelled"),
        "{}",
        reading.stderr
    );
    let declared_ending = declared(&["example", "query", "sessions"], |call, _| {
        call.settle(&incomplete, words)
    });
    assert_eq!(
        (declared_ending.exit, declared_ending.stderr.as_str()),
        (2, "")
    );
}

#[test]
fn help_shows_the_table_of_exit_codes_made_from_the_codes_of_the_endings() {
    let help = example(&["example", "--help"], |_, _| {
        panic!("the tool must not run")
    });
    let table = "Exit codes:
  0    answered; with an expectation, it is met; also help and the version
  1    answered, and the expectation is not met
  2    incomplete: the listed part is real, and the evidence gaps are named
  3    refused: the outcome names the reason
  4    unavailable: something the operation needs is missing, and the outcome names the command that gets it
  64   the command was not well formed; it never reached the tool
  70   the outcome could not be written to standard output
  130  cancelled, after a signal to interrupt or to terminate";
    assert!(help.stdout.ends_with(table), "{}", help.stdout);
    let operation = declared(&["example", "refs", "--help"], never);
    assert!(operation.stdout.contains(table), "{}", operation.stdout);
}

#[test]
fn a_command_line_that_follows_its_contract_has_no_surface_fault() {
    assert_eq!(
        super::surface_faults::<Declared>(&declared_tool()),
        Vec::<String>::new()
    );
    assert_eq!(
        commands::<Declared>(),
        [
            "example refs",
            "example can-delete",
            "example query sessions"
        ]
    );
}

#[test]
fn each_way_a_command_line_leaves_its_contract_is_a_surface_fault() {
    let previewed = LIST.replacen("\"previewed\":false", "\"previewed\":true", 1);
    let renamed = LIST.replace("example query sessions", "example query session");
    let reworded = LIST.replace(SESSIONS, "Which sessions are there?");
    let hosted = LIST.replacen(
        "\"idempotent\":true",
        "\"hostOptions\":[{\"name\":\"sessions\",\"values\":[\"call\",\"kept\"]}],\"idempotent\":true",
        1,
    );
    let sectioned = LIST.replacen(
        "{\"tool\":\"example\",",
        "{\"tool\":\"example\",\"description\":{\"section\":\"evidence\",\"type\":\"Matrix\"},",
        1,
    );
    let build = super::Build::new("1.2.3", None, None);
    let cases = [
        (
            super::Tool::new(&sectioned, build).reading("example can-delete", "example refs"),
            vec![
                "the section of describe is None, and the contract declares Some(\"evidence\")".to_owned(),
            ],
        ),
        (
            super::Tool::new(&hosted, build).reading("example can-delete", "example refs"),
            vec![
                "example refs: --sessions takes None, and the contract declares [\"call\", \"kept\"]".to_owned(),
            ],
        ),
        (
            super::Tool::new(&previewed, build).reading("example can-delete", "example refs"),
            vec!["example refs: --apply is missing, and the operation is previewed".to_owned()],
        ),
        (
            super::Tool::new(&renamed, build).reading("example can-delete", "example refs"),
            vec![
                "the command line has the commands [\"example refs\", \"example query sessions\"], and the contract [\"example refs\", \"example query session\"]".to_owned(),
            ],
        ),
        (
            super::Tool::new(&reworded, build).reading("example can-delete", "example refs"),
            vec![
                "example query sessions: its help says Some(\"Which sessions exist in a scope.\"), and its question is \"Which sessions are there?\"".to_owned(),
            ],
        ),
        (
            super::Tool::new(LIST, build).reading("example can-delete", "example uses"),
            vec!["example can-delete is a second reading of example uses, and one of them is not there".to_owned()],
        ),
    ];
    for (tool, faults) in cases {
        assert_eq!(super::surface_faults::<Declared>(&tool), faults);
    }
}

#[test]
fn describe_is_the_hosts_command_and_not_an_operation_of_the_tool() {
    // Without the contract there is no describe, and the word is refused as any unknown word.
    let refused = example(&["example", "describe"], |_, _| {
        panic!("the tool must not run")
    });
    assert_eq!(refused.exit, 64);
}
