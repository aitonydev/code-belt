//! Go module edges: each import has an edge to every file of the imported package that the build
//! compiles, as `go list` reads it.

use crate::asking::{list, text};
use crate::graph::answer;
use crate::keys::workspace;

#[test]
#[ignore = "requires the Go toolchain on PATH, which the repository does not pin"]
fn a_go_import_reaches_the_files_its_build_compiles_and_an_unloaded_package_is_a_gap() {
    let root = workspace(
        &[
            ("go.mod", "module example.com/app\n\ngo 1.22\n"),
            (
                "cmd/main.go",
                "package main\n\nimport (\n\t\"fmt\"\n\n\t\"example.com/app/store\"\n\t\"example.com/app/missing\"\n)\n\nfunc main() { fmt.Println(store.Name, missing.X) }\n",
            ),
            ("store/store.go", "package store\n\nconst Name = \"s\"\n"),
            ("store/other.go", "package store\n\nconst other = 1\n"),
            (
                "store/store_windows.go",
                "//go:build windows\n\npackage store\n\nconst windows = 1\n",
            ),
            (
                "store/store_test.go",
                "package store\n\nimport \"testing\"\n\nfunc TestName(t *testing.T) {}\n",
            ),
        ],
        false,
    );
    let found = answer(root.path(), &["uses", "cmd/main.go", "--json"], 2);
    let edges: Vec<(&str, &str)> = list(&found["value"]["moduleEdges"])
        .iter()
        .map(|edge| (text(&edge["from"]["file"]), text(&edge["to"])))
        .collect();
    assert_eq!(
        edges,
        [
            ("cmd/main.go", "store/other.go"),
            ("cmd/main.go", "store/store.go")
        ],
        "{found}"
    );
    let gaps = list(&found["coverage"]["gaps"]);
    assert_eq!(gaps.len(), 1, "{found}");
    assert!(
        text(&gaps[0]["reason"]).contains("go list could not load"),
        "{found}"
    );
}

#[test]
#[ignore = "requires the Go toolchain and gopls on PATH, which the repository does not pin"]
fn a_gopls_answer_names_the_version_that_gopls_prints() {
    let root = workspace(
        &[
            ("go.mod", "module example.com/app\n\ngo 1.22\n"),
            (
                "app.go",
                "package app\n\nfunc Value() int { return 1 }\n\nfunc Use() int { return Value() }\n",
            ),
        ],
        false,
    );
    let printed = std::process::Command::new("gopls")
        .arg("version")
        .output()
        .expect("gopls runs");
    let printed = String::from_utf8_lossy(&printed.stdout);
    let found = answer(root.path(), &["refs", "app.go#Value", "--json"], 0);
    let version = text(&found["value"]["provider"]["version"]);
    assert!(
        printed.contains(&format!("v{version}")),
        "{version} is not in {printed}"
    );
}

#[test]
#[ignore = "requires the Go toolchain and gopls on PATH, which the repository does not pin"]
fn go_fields_have_references_while_methods_have_implementations() {
    let root = workspace(
        &[
            ("go.mod", "module example.com/app\n\ngo 1.22\n"),
            (
                "app.go",
                "package app\n\ntype Labelled interface { Label() string }\ntype Event struct { SubjectID string }\nfunc (e Event) Label() string { return e.SubjectID }\nfunc New() Event { return Event{SubjectID: \"ok\"} }\n",
            ),
        ],
        false,
    );
    let query = |target| answer(root.path(), &["refs", target, "--json"], 0);
    let field = query("app.go#Event.SubjectID");
    let references = list(&field["value"]["references"]);
    let lines: Vec<_> = references
        .iter()
        .map(|site| site["span"]["start"]["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [5, 6], "{field}");
    let method = query("app.go#Labelled.Label");
    let implementations = list(&method["value"]["implementations"]);
    assert_eq!(implementations.len(), 1, "{method}");
    assert_eq!(implementations[0]["span"]["start"]["line"], 5, "{method}");
}
