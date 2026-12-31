//! Gaps: a path with brackets, an ignore file, a malformed symbol, a missing server and a refused question.

use super::*;

#[test]
fn a_path_with_brackets_a_sign_or_a_space_is_found_like_any_other() {
    let folders = ["(group)", "@slot", "[id]", "with space"];
    let mut files = vec![(
        "src/core.ts".to_owned(),
        "export function pathTop(): number {\n  return 1;\n}\n",
    )];
    for folder in folders {
        files.push((
            format!("src/app/{folder}/use.ts"),
            "import { pathTop } from '../../core';\nexport const got = pathTop();\n",
        ));
    }
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), *text))
        .collect();
    let root = workspace(&files, true);
    let answer = outcome(root.path(), "refs", "src/core.ts#pathTop", &[], 0);
    assert_eq!(answer["kind"], "answered");
    let expected: BTreeSet<String> = folders
        .iter()
        .flat_map(|folder| {
            [
                format!("src/app/{folder}/use.ts:1:10"),
                format!("src/app/{folder}/use.ts:2:20"),
            ]
        })
        .collect();
    assert_eq!(references(&answer["value"]), expected);
}

/// One file of VS Code holds one, and `refs` of a name that it spells was refused as a whole. A
/// name on the very line of the return was left out, so the answer said that nothing uses it.
#[test]
fn a_file_with_a_lone_carriage_return_is_a_gap_and_the_others_keep_their_references() {
    let used = "import { pathTop } from './core';\nexport const odd = pathTop;\n";
    for odd in [
        format!("// one\r// two\n{used}"),
        format!("// one\r{used}"),
        used.replace('\n', "\r"),
    ] {
        assert_lone_return_is_a_gap(&odd);
    }
}

fn assert_lone_return_is_a_gap(odd: &str) {
    let root = workspace(
        &[
            ("src/core.ts", "export const pathTop = 1;\n"),
            (
                "src/use.ts",
                "import { pathTop } from './core';\nexport const got = pathTop;\n",
            ),
            ("src/odd.ts", odd),
        ],
        true,
    );
    let answer = outcome(root.path(), "refs", "src/core.ts#pathTop", &[], 2);
    let expected = ["src/use.ts:1:10", "src/use.ts:2:20"].map(str::to_owned);
    assert_eq!(references(&answer["value"]), expected.into());
    let gaps = answer["coverage"]["gaps"].as_array().expect("gaps");
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert_eq!(gaps[0]["file"], "src/odd.ts");
    assert!(
        text(&gaps[0]["reason"]).contains("a carriage return without a line feed"),
        "{gaps:?}"
    );
}

#[test]
fn an_ignore_file_is_honoured_in_a_folder_that_is_no_git_repository() {
    let root = workspace(
        &[
            (".gitignore", "generated/\n"),
            ("src/kept.ts", "export const kept = 1;\n"),
            (
                "generated/note.ts",
                "// kept is named here, in a folder that the ignore file names.\nexport const other = 2;\n",
            ),
        ],
        false,
    );
    assert!(!root.path().join(".git").exists());
    let answer = outcome(root.path(), "refs", "src/kept.ts#kept", &[], 0);
    assert_eq!(answer["kind"], "answered");
    assert_eq!(answer["coverage"]["population"], 1);
    assert_eq!(
        others(&answer["value"]),
        BTreeMap::from([("src/kept.ts:1:14".to_owned(), "declaration".to_owned())])
    );
}

#[test]
fn a_symbol_that_is_not_well_formed_never_reaches_the_tool() {
    let root = workspace(&[("src/kept.ts", "export const kept = 1;\n")], true);
    for operation in ["refs", "can-delete"] {
        let output = code(root.path(), &[operation, "src/kept.ts#", "--json"]);
        assert_eq!(output.status.code(), Some(64), "{operation}");
        assert_eq!(stdout(&output), "", "{operation}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("the name of a symbol"),
            "{operation}"
        );
    }
    // A workspace that is no folder is a refusal of the contract: the request was well formed.
    let missing = root.path().join("not-here");
    let refused = outcome(&missing, "refs", "src/kept.ts#kept", &[], 3);
    assert_eq!(refused["refusal"]["kind"], "workspace_not_read");
}

#[test]
fn an_identifier_that_the_provider_does_not_resolve_keeps_can_delete_from_yes() {
    let root = make_fixture("typescript");
    // The file imports nothing, so the name resolves to no declaration.
    std::fs::write(
        root.path().join("packages/app/src/unresolved.ts"),
        "export const unresolved = deadExport();\n",
    )
    .expect("a source file");
    let target = "packages/core/src/unused.ts#deadExport";
    let answer = incomplete(root.path(), target);
    assert_eq!(
        answer["coverage"]["gaps"],
        json!([{
            "kind": "no_verdict",
            "file": "packages/app/src/unresolved.ts",
            "at": [{ "line": 1, "column": 27 }],
            "reason": "the provider gave no definition for this identifier",
        }])
    );
    assert_eq!(answer["coverage"]["population"], 2);
}

/// `refs` with a search path that holds no language server: unavailable, with exit code 4.
fn without_servers(root: &Path, target: &str) -> Value {
    let output = crate::asking::command()
        .args(["refs", target, "--json"])
        .arg("--workspace")
        .arg(root)
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("run code with no language server on the search path");
    assert_eq!(output.status.code(), Some(4));
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(answer["kind"], "unavailable");
    answer
}

#[test]
fn a_rust_question_without_rust_analyzer_is_unavailable_and_names_how_to_install_it() {
    let root = workspace(&[("src/lib.rs", "pub fn alone() {}\n")], false);
    let answer = without_servers(root.path(), "src/lib.rs#alone");
    assert_eq!(
        answer["missing"]["what"],
        "the rust-analyzer Rust language server"
    );
    assert!(text(&answer["missing"]["getItWith"]).contains("rustup component add rust-analyzer"));
}

#[test]
fn a_missing_server_is_unavailable_and_the_outcome_names_the_command_that_checks_it() {
    let root = make_fixture("typescript");
    let answer = without_servers(root.path(), "packages/core/src/unused.ts#deadExport");
    assert_eq!(
        answer["missing"]["what"],
        "the tsrs TypeScript language server"
    );
    assert!(text(&answer["missing"]["getItWith"]).contains("tsrs --version"));
    // The same question has an answer when the server is on the search path.
    outcome(
        root.path(),
        "refs",
        "packages/core/src/unused.ts#deadExport",
        &[],
        0,
    );
}
