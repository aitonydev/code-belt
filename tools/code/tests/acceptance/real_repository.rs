//! The acceptance of `refs` on a real repository: its key, checked in place. The lead runs it
//! with `cargo nextest run --locked -p code -P acceptance`, and names the data in two variables.

use std::path::PathBuf;

use serde_json::Value;

use crate::asking::{assert_pinned_tsrs, code, keyed, list, others_with, references, text};

/// Upstream `defined` assertions describe graph paths, including intermediate aliases. Keep
/// their full lists independently of any comparison with compiler definition targets.
#[test]
fn stack_graphs_multi_value_keys_match_the_complete_upstream_assertions() {
    let root = PathBuf::from(
        std::env::var("CODE_BELT_STACK_GRAPHS_ROOT").expect("set CODE_BELT_STACK_GRAPHS_ROOT to the pinned source"),
    );
    let key: Value = serde_json::from_str(include_str!("../corpus/github-stack-graphs.json")).expect("the upstream key");
    let source = root.join(text(&key["root"]));
    let mut targets = 0;
    let assertions = list(&key["assertions"]);
    assert_eq!(assertions.len(), 29);
    for assertion in assertions {
        let contents = std::fs::read_to_string(source.join(text(&assertion["file"]))).expect("the pinned test source");
        let line = usize::try_from(
            assertion["assertionLine"]
                .as_u64()
                .expect("the assertion line"),
        )
        .expect("a source line fits usize");
        let actual = contents
            .lines()
            .nth(line - 1)
            .expect("the source assertion");
        let (_, values) = actual.split_once("defined:").expect("a defined assertion");
        let actual: Vec<u64> = values
            .split(',')
            .map(|value| value.trim().parse().expect("an upstream line number"))
            .collect();
        let expected: Vec<u64> = list(&assertion["upstreamLines"])
            .iter()
            .map(|value| value.as_u64().expect("a keyed line number"))
            .collect();
        assert_eq!(actual, expected, "{}:{line}", text(&assertion["file"]));
        targets += expected.len();
    }
    assert_eq!(targets, 67);
}

/// The key of a real repository, checked in place. Its paths stay outside this repository:
/// `CODE_BELT_REAL_ROOT` is a copy of the repository that nothing writes to, and `CODE_BELT_REAL_KEY`
/// is the key that was made for that copy.
#[test]
fn the_key_of_a_real_repository_holds_in_place() {
    let root =
        PathBuf::from(std::env::var("CODE_BELT_REAL_ROOT").expect("set CODE_BELT_REAL_ROOT to the copy of the repository"));
    let key_path = std::env::var("CODE_BELT_REAL_KEY").expect("set CODE_BELT_REAL_KEY to its key");
    assert_pinned_tsrs();
    let key: Value = serde_json::from_slice(&std::fs::read(key_path).expect("the key")).expect("the key is JSON");
    let (mut symbols, mut places) = (0, 0);
    for symbol in list(&key["symbols"]) {
        let declaration = text(&symbol["declaration"]);
        let mut parts = declaration.rsplitn(3, ':');
        let (_column, line, file) = (
            parts.next().expect("a column"),
            parts.next().expect("a line"),
            parts.next().expect("a file"),
        );
        // The number of the symbol stands for its name in a message: a name of the real
        // repository stays out of the output of this test.
        let number = symbols + 1;
        let target = format!("{file}#{}", text(&symbol["symbol"]));
        let output = code(&root, &["refs", &target, "--json", "--line", line]);
        assert_eq!(output.status.code(), Some(0), "symbol {number}");
        let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
        assert_eq!(answer["kind"], "answered", "symbol {number}");
        let value = &answer["value"];
        let expected = keyed(&symbol["sites"]);
        let found = references(value);
        assert_eq!(
            (
                found.difference(&expected).count(),
                expected.difference(&found).count()
            ),
            (0, 0),
            "symbol {number}: places that the key does not hold, and keyed places that are missing"
        );
        assert!(
            others_with(value, "declaration").contains(declaration),
            "symbol {number}: the keyed declaration is a declaration of the answer"
        );
        assert_eq!(
            found.intersection(&keyed(&symbol["notReferences"])).count(),
            0,
            "symbol {number}: a place that the key says is no reference"
        );
        symbols += 1;
        places += found.len();
    }
    assert_eq!((symbols, places), (16, 202));
    println!("{symbols} symbols and {places} reference places of the real repository match the key");
}

/// These keys describe terminal native targets, independently of upstream alias-path lists.
#[test]
fn stack_graphs_unnamed_definitions_keep_the_native_terminal_ranges() {
    let projects = PathBuf::from(
        std::env::var("CODE_BELT_STACK_GRAPHS_PROJECTS")
            .expect("set CODE_BELT_STACK_GRAPHS_PROJECTS to the generated public projects"),
    );
    let key: Value = serde_json::from_str(include_str!("../corpus/github-stack-graphs.json")).expect("the native key");
    let cases = list(&key["nativeDefinitions"]["cases"]);
    assert_eq!(cases.len(), 4);
    for case in cases {
        let source = projects.join(text(&case["file"]).replace('/', "__"));
        let workspace = tempfile::tempdir().expect("a faithful private copy");
        let mut before = std::collections::BTreeMap::new();
        for entry in std::fs::read_dir(&source).expect("the generated project") {
            let entry = entry.expect("a project file");
            assert!(entry.file_type().expect("file type").is_file());
            let bytes = std::fs::read(entry.path()).expect("project bytes");
            std::fs::write(workspace.path().join(entry.file_name()), &bytes).expect("faithful bytes");
            before.insert(entry.file_name(), bytes);
        }
        let output = code(
            workspace.path(),
            &["find", "--at", text(&case["query"]), "--json"],
        );
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}: {output:?}",
            text(&case["file"])
        );
        let answer: Value = serde_json::from_slice(&output.stdout).expect("an outcome");
        assert_eq!(answer["kind"], "answered");
        assert_eq!(answer["coverage"]["population"], 1);
        let definitions = list(&answer["value"]["definitions"]);
        let targets: Vec<_> = definitions
            .iter()
            .map(|definition| {
                assert_eq!(definition["kind"], "workspace_target");
                assert_eq!(definition["origin"]["source"], "language_provider");
                assert_eq!(definition["origin"]["program"]["name"], "tsrs");
                assert!(definition.get("found").is_none());
                definition["range"].clone()
            })
            .collect();
        assert_eq!(targets, list(&case["targets"]), "{}", text(&case["file"]));
        let after: std::collections::BTreeMap<_, _> = std::fs::read_dir(workspace.path())
            .expect("copy after the read")
            .map(|entry| {
                let entry = entry.expect("entry");
                (
                    entry.file_name(),
                    std::fs::read(entry.path()).expect("bytes"),
                )
            })
            .collect();
        assert_eq!(before, after, "all copied bytes remain unchanged");
    }
}
