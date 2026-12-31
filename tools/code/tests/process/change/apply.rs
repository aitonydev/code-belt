//! `change apply` on a plan that it reads from standard input. A plan whose files moved on is refused,
//! a target that is no longer a plain file is refused, and a request that is missing is refused. Each
//! refusal writes nothing and keeps no receipt.

use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{apply_request, call, digests, receipts, rename};
use crate::keys::make_fixture;

/// The plan of a rename of `helper` to `assist`, read before the files move on.
fn planned(root: &Path, state: &Path) -> Value {
    let (code, answer) = rename(root, state, &["assist"]);
    assert_eq!(code, Some(0), "{answer}");
    answer["value"]["plan"].clone()
}

/// A Rust fixture, its state folder, and the plan of its rename, read before any file moves on.
fn fixture_with_plan() -> (TempDir, TempDir, Value) {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let plan = planned(root.path(), state.path());
    (root, state, plan)
}

/// Applies a plan that must be refused: exit 3, and no byte of the fixture and no receipt written.
/// Returns the refusal.
fn refused_apply(root: &Path, state: &Path, plan: &Value) -> Value {
    let before = digests(root);
    let (code, answer) = apply_request(root, state, &json!({ "plan": plan }));
    assert_eq!(code, Some(3), "{answer}");
    assert_eq!(digests(root), before, "a refused plan writes nothing");
    assert!(!receipts(state).exists(), "a refused plan keeps no receipt");
    answer
}

#[test]
fn an_unchanged_rename_plan_is_applied_and_verified() {
    let (root, state, plan) = fixture_with_plan();
    let (status, answer) = apply_request(root.path(), state.path(), &json!({ "plan": plan }));
    assert_eq!(status, Some(0), "{answer}");
    assert_eq!(answer["kind"], "answered", "{answer}");
    assert_eq!(
        answer["value"]["applied"],
        json!(["src/lib.rs"]),
        "{answer}"
    );
    assert_eq!(
        answer["value"]["verification"]["kind"], "passed",
        "{answer}"
    );
    let source = std::fs::read_to_string(root.path().join("src/lib.rs")).expect("the source");
    assert!(source.contains("fn assist(") && source.contains("assist("));
    assert!(!source.contains("helper("));
    assert!(receipts(state.path()).is_dir());
}

/// The compiler answers for no comment, string or other text, so a rename names the lines it left. They
/// are no part of the change: a text that no build reads and that is saved after the preview does not
/// refuse the plan.
#[test]
fn a_rename_names_the_lines_it_left_and_a_save_of_one_does_not_refuse_its_plan() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let guide = root.path().join("guide.txt");
    std::fs::write(&guide, "Guide\n\nCall helper.\n").expect("a text");
    let plan = planned(root.path(), state.path());
    let left = json!({ "kind": "listed", "files": [{ "file": "guide.txt", "lines": [3] }] });
    assert_eq!(plan["mentions"], left, "{plan}");
    let preview = ["change", "rename", "src/lib.rs#helper", "assist"];
    let output = call(root.path(), state.path(), &preview, None, &[]);
    let said = String::from_utf8_lossy(&output.stdout);
    let named = "still spelled outside its code, not edited; read each line:\n  guide.txt  3\n";
    assert!(said.contains(named), "{said}");

    std::fs::write(&guide, "Call helper.\n").expect("a save");
    let (status, answer) = apply_request(root.path(), state.path(), &json!({ "plan": plan }));
    assert_eq!(status, Some(0), "{answer}");
    assert_eq!(answer["value"]["mentions"], left, "{answer}");
}

#[test]
fn a_legacy_plan_has_to_be_previewed_again_before_it_can_write() {
    let (root, state, mut plan) = fixture_with_plan();
    plan.as_object_mut().expect("plan object").remove("intent");
    let answer = refused_apply(root.path(), state.path(), &plan);
    assert_eq!(
        answer["refusal"]["why"]["kind"], "malformed_plan",
        "{answer}"
    );
}

#[test]
fn a_plan_whose_file_was_saved_since_it_was_read_is_refused_and_the_save_stays() {
    let (root, state, plan) = fixture_with_plan();
    let lib = root.path().join("src/lib.rs");
    let mut saved = std::fs::read_to_string(&lib).expect("the source");
    saved.push_str("// saved after the plan was read\n");
    std::fs::write(&lib, &saved).expect("the editor's save");
    let answer = refused_apply(root.path(), state.path(), &plan);
    assert_eq!(answer["refusal"]["kind"], "snapshot_changed", "{answer}");
    assert_eq!(answer["refusal"]["file"], "src/lib.rs", "{answer}");
    assert_eq!(
        std::fs::read_to_string(&lib).expect("the source"),
        saved,
        "the editor's save stays"
    );
}

#[test]
fn a_new_cargo_target_requires_fresh_rename_admission() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    std::fs::write(root.path().join(".gitignore"), "/tests/\n").expect("an ignored test directory");
    let plan = planned(root.path(), state.path());
    let tests = root.path().join("tests");
    std::fs::create_dir(&tests).expect("integration test directory");
    std::fs::write(tests.join("late.rs"), "#[test]\nfn late() {}\n").expect("new test target");
    let answer = refused_apply(root.path(), state.path(), &plan);
    assert_eq!(
        answer["refusal"]["why"]["kind"], "malformed_plan",
        "{answer}"
    );
    assert_eq!(
        std::fs::read_to_string(tests.join("late.rs")).expect("the editor's file"),
        "#[test]\nfn late() {}\n"
    );
}

#[test]
fn stored_rename_and_delete_refuse_a_new_reference_in_a_rust_test() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let target = "src/lib.rs#total";
    let previews = [
        vec!["change", "rename", target, "new_total", "--json"],
        vec!["change", "delete", target, "--json"],
    ];
    let plans = previews.map(|args| {
        let output = call(root.path(), state.path(), &args, None, &[]);
        let answer: Value = serde_json::from_slice(&output.stdout).expect("a preview outcome");
        assert_eq!(output.status.code(), Some(0), "{answer}");
        answer["value"]["plan"].clone()
    });
    let tests = root.path().join("tests");
    std::fs::create_dir(&tests).expect("integration test directory");
    let source = "#[test]\nfn newly_added() { assert_eq!(carto_rust_fixture::total(1), 3); }\n";
    std::fs::write(tests.join("late.rs"), source).expect("save the new source");
    for plan in plans {
        refused_apply(root.path(), state.path(), &plan);
    }
    assert_eq!(
        std::fs::read_to_string(tests.join("late.rs")).expect("the saved source"),
        source
    );
}

#[test]
fn a_target_that_gained_a_second_name_is_refused_before_any_write() {
    let (root, state, plan) = fixture_with_plan();
    std::fs::hard_link(
        root.path().join("src/lib.rs"),
        root.path().join("mirror.rs"),
    )
    .expect("a second name for the target");
    let answer = refused_apply(root.path(), state.path(), &plan);
    assert_eq!(
        answer["refusal"]["why"]["kind"], "unsafe_target",
        "{answer}"
    );
}

#[test]
fn a_target_replaced_by_a_symlink_is_refused_and_the_link_stays() {
    let (root, state, plan) = fixture_with_plan();
    let lib = root.path().join("src/lib.rs");
    let elsewhere = root.path().join("elsewhere.rs");
    std::fs::rename(&lib, &elsewhere).expect("the source moves aside");
    std::os::unix::fs::symlink(&elsewhere, &lib).expect("a symlink in its place");
    let answer = refused_apply(root.path(), state.path(), &plan);
    assert_eq!(
        answer["refusal"]["why"]["kind"], "unsafe_target",
        "{answer}"
    );
    assert!(
        std::fs::symlink_metadata(&lib)
            .expect("the target")
            .file_type()
            .is_symlink(),
        "the link stays where the editor put it"
    );
}

/// The answer of a command that is refused.
fn refused(root: &Path, state: &Path, args: &[&str]) -> Value {
    let output = call(root, state, args, None, &[]);
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(output.status.code(), Some(3), "{answer}");
    answer
}

#[test]
fn change_apply_without_a_request_is_refused_before_anything_runs() {
    let root = make_fixture("rust");
    let state = tempfile::tempdir().expect("a state folder");
    let before = digests(root.path());
    let answer = refused(root.path(), state.path(), &["change", "apply", "--json"]);
    assert_eq!(
        answer["refusal"]["why"]["kind"], "malformed_plan",
        "{answer}"
    );
    assert_eq!(digests(root.path()), before);
    assert!(!receipts(state.path()).exists());
}

#[test]
#[ignore = "requires the Go toolchain and gopls on PATH, which the repository does not pin"]
fn a_rename_that_gopls_declines_is_a_refused_change_with_its_reason() {
    let root = tempfile::tempdir().expect("a module");
    let state = tempfile::tempdir().expect("a state folder");
    let main = "package main\n\ntype Speaker interface{ Speak() }\n\ntype dog struct{}\n\nfunc (dog) Speak() {}\n\nvar _ Speaker = dog{}\n\nfunc main() {}\n";
    std::fs::write(root.path().join("go.mod"), "module pets\n\ngo 1.22\n").expect("go.mod");
    std::fs::write(root.path().join("main.go"), main).expect("main.go");
    let rename = [
        "change",
        "rename",
        "main.go#dog.Speak",
        "Bark",
        "--apply",
        "--json",
    ];
    let answer = refused(root.path(), state.path(), &rename);
    assert_eq!(
        answer["refusal"]["why"]["kind"],
        json!("rename_declined"),
        "{answer}"
    );
    assert!(answer.to_string().contains("assignable"), "{answer}");
    assert_eq!(
        std::fs::read_to_string(root.path().join("main.go")).expect("main.go"),
        main
    );
}

#[test]
#[ignore = "requires the Go toolchain and gopls on PATH, which the repository does not pin"]
fn a_go_method_named_alone_is_renamed_with_its_examples_and_what_no_build_holds_is_a_gap() {
    let root = tempfile::tempdir().expect("a module");
    let state = tempfile::tempdir().expect("a state folder");
    let files = GO_FILES;
    let nested = CONSUMER;
    std::fs::create_dir_all(root.path().join("testdata/app")).expect("a folder");
    std::fs::create_dir(root.path().join("consumer")).expect("a nested module");
    for (file, text) in files.into_iter().chain(nested) {
        std::fs::write(root.path().join(file), text).expect("a source");
    }
    let mut rename = vec![
        "change",
        "rename",
        "dog.go#Run",
        "Walk",
        "--apply",
        "--json",
    ];
    let blocked = call(root.path(), state.path(), &rename, None, &[]);
    assert_eq!(blocked.status.code(), Some(2));
    let refused: Value = serde_json::from_slice(&blocked.stdout).expect("one line of JSON");
    assert_eq!(refused["value"]["effected"], "planned");
    for (file, expected) in files.into_iter().chain(nested) {
        let bytes = std::fs::read_to_string(root.path().join(file)).expect("a source");
        assert_eq!(bytes, expected, "{file}");
    }
    rename.push("--accept-gaps");
    let output = call(root.path(), state.path(), &rename, None, &[]);
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    assert_eq!(output.status.code(), Some(2), "{answer}");
    let gaps = answer["coverage"]["gaps"].to_string();
    assert!(
        gaps.contains("tagged.go") && gaps.contains("go:build"),
        "{answer}"
    );
    for (file, text) in &files[1..] {
        let after = std::fs::read_to_string(root.path().join(file)).expect("a source");
        let expected = if matches!(*file, "tagged.go" | "cat.go") {
            (*text).to_owned()
        } else {
            text.replace("Run", "Walk")
        };
        assert_eq!(after, expected, "{file}");
    }
    let consumer = std::fs::read_to_string(root.path().join("consumer/main.go")).expect("a nested consumer");
    assert_eq!(
        consumer,
        nested[1].1.replace("pets.Dog{}.Run", "pets.Dog{}.Walk")
    );
    let manifest = std::fs::read_to_string(root.path().join("consumer/go.mod")).expect("the nested manifest");
    assert_eq!(manifest, nested[0].1);
}

/// The places of a gap list, as file, line and column. A gap of a whole file has no place.
fn gap_places(answer: &Value) -> Vec<(String, u64, u64)> {
    let gaps = answer["coverage"]["gaps"].as_array();
    gaps.into_iter()
        .flatten()
        .map(|gap| gap.get("gap").unwrap_or(gap))
        .flat_map(|gap| {
            let file = gap["file"].as_str().unwrap_or_default().to_owned();
            let at = gap["at"].as_array().into_iter().flatten();
            at.map(move |at| {
                let number = |name: &str| at[name].as_u64().unwrap_or_default();
                (file.clone(), number("line"), number("column"))
            })
        })
        .collect()
}

/// A target, the files of its project, and the place that no server settles.
type OpenPlace<'a> = (
    &'static str,
    &'a [(&'static str, &'static str)],
    (&'static str, u64, u64),
);

/// `refs` and `change rename` look at the same places. One that `refs` has no verdict for is no place
/// that a rename may leave in silence.
#[test]
fn a_rename_names_each_place_that_refs_has_no_verdict_for() {
    let typescript = r#"{"compilerOptions":{"module":"nodenext","noEmit":true},"include":["*.ts"]}"#;
    let javascript = r#"{"compilerOptions":{"allowJs":true,"noEmit":true},"include":["*.js"]}"#;
    let cases: [OpenPlace<'_>; 3] = [
        (
            "dog.ts#bark",
            &[
                ("tsconfig.json", typescript),
                ("dog.ts", "export function bark(): void {}\n"),
                (
                    "cat.ts",
                    "import { bark } from \"./dog.js\";\ndeclare const far: any;\nbark();\nfar.bark();\n",
                ),
            ],
            ("cat.ts", 4, 5),
        ),
        (
            "dog.js#bark",
            &[
                ("tsconfig.json", javascript),
                ("dog.js", "exports.bark = function () {};\n"),
                (
                    "cat.js",
                    "const { bark } = require(\"./dog\");\nconst far = require(process.argv[2]);\nbark();\nfar.bark();\n",
                ),
            ],
            ("cat.js", 4, 5),
        ),
        (
            "dog.py#bark",
            &[
                ("dog.py", "def bark(): pass\n"),
                (
                    "cat.py",
                    "from dog import bark\nimport far\nbark()\nfar.bark()\n",
                ),
            ],
            ("cat.py", 4, 5),
        ),
    ];
    for (target, files, (file, line, column)) in cases {
        let root = tempfile::tempdir().expect("a project");
        let state = tempfile::tempdir().expect("a state folder");
        for (file, text) in files {
            std::fs::write(root.path().join(file), text).expect("a source");
        }
        let place = (file.to_owned(), line, column);
        for asked in [
            &["refs", target, "--json"][..],
            &["change", "rename", target, "woof", "--json"][..],
        ] {
            let output = call(root.path(), state.path(), asked, None, &[]);
            let answer: Value = serde_json::from_slice(&output.stdout).expect("one line of JSON");
            assert!(
                gap_places(&answer).contains(&place),
                "{asked:?} names {place:?}: {answer}"
            );
        }
    }
}

/// gopls gives no definition anywhere when Go cannot load the packages, and its rename is then only
/// the file it was asked in.
#[test]
#[ignore = "requires the Go toolchain and gopls on PATH, which the repository does not pin"]
fn a_go_rename_names_the_uses_that_an_unloaded_package_hides() {
    let root = tempfile::tempdir().expect("a module");
    let state = tempfile::tempdir().expect("a state folder");
    let files = [
        ("go.mod", "module pets\n\ngo 1.22\n"),
        ("dog.go", "package pets\n\nfunc bark() {}\n"),
        ("cat.go", "package pets\n\nfunc hiss() { bark() }\n"),
    ];
    for (file, text) in files {
        std::fs::write(root.path().join(file), text).expect("a source");
    }
    let rename = ["change", "rename", "dog.go#bark", "woof", "--json"];
    let output = crate::asking::command()
        .args(rename)
        .current_dir(root.path())
        .env("XDG_STATE_HOME", state.path())
        .env("CGO_ENABLED", "0")
        .env("GOFLAGS", "-mod=readonly -toolexec=/bin/false")
        .output()
        .expect("a rename");
    let answer = String::from_utf8(output.stdout).expect("one line of JSON");
    assert_ne!(output.status.code(), Some(0), "{answer}");
    assert!(answer.contains("cat.go"), "{answer}");
}

const DOG: &str = "package p;\npublic class Dog {\n    public void bark() {}\n}\n";
const CAT: &str = "package q;\nimport p.Dog;\npublic class Cat {\n    void hiss() { new Dog().bark(); }\n}\n";

/// A Maven project of two modules, where the parent of each module is the root or cannot be found.
fn java_modules(root: &Path, (dog, cat): (&str, &str)) {
    let module = |parent: &str, name: &str, more: &str| {
        format!(
            "<project><modelVersion>4.0.0</modelVersion><parent><groupId>g</groupId><artifactId>{parent}</artifactId><version>1</version></parent><artifactId>{name}</artifactId>{more}</project>"
        )
    };
    let uses = "<dependencies><dependency><groupId>g</groupId><artifactId>dog</artifactId><version>1</version></dependency></dependencies>";
    let top = "<project><modelVersion>4.0.0</modelVersion><groupId>g</groupId><artifactId>root</artifactId><version>1</version><packaging>pom</packaging><modules><module>dog</module><module>cat</module></modules></project>";
    for (file, text) in [
        ("pom.xml", top.to_owned()),
        ("dog/pom.xml", module(dog, "dog", "")),
        ("cat/pom.xml", module(cat, "cat", uses)),
        ("dog/src/main/java/p/Dog.java", DOG.to_owned()),
        ("cat/src/main/java/q/Cat.java", CAT.to_owned()),
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
        std::fs::write(path, text).expect("a source");
    }
}

/// jdtls answers a rename with what it could load: with nothing, or with one module of two.
#[test]
#[ignore = "requires Java and jdtls on PATH, which the repository does not pin"]
fn a_java_rename_is_never_complete_over_a_module_that_did_not_load() {
    let rename = [
        "change",
        "rename",
        "dog/src/main/java/p/Dog.java#Dog.bark",
        "woof",
        "--json",
    ];
    for (parents, code, expected) in [
        (("root", "root"), 0, "cat/src/main/java/q/Cat.java"),
        (("root", "missing"), 2, "cat/src/main/java/q/Cat.java"),
        (("missing", "missing"), 3, "cannot rename"),
    ] {
        let root = tempfile::tempdir().expect("a project");
        let state = tempfile::tempdir().expect("a state folder");
        java_modules(root.path(), parents);
        let output = call(root.path(), state.path(), &rename, None, &[]);
        let answer = String::from_utf8(output.stdout).expect("one line of JSON");
        assert_eq!(output.status.code(), Some(code), "{parents:?}: {answer}");
        assert!(answer.contains(expected), "{parents:?}: {answer}");
    }
}

const GO_FILES: [(&str, &str); 6] = [
    ("go.mod", "module pets\n\ngo 1.22\n"),
    (
        "dog.go",
        "package pets\n\ntype Dog struct{}\n\nfunc (Dog) Run() {}\n",
    ),
    (
        "cat.go",
        "package pets\n\ntype Cat struct{}\n\nfunc (Cat) Run() {}\n\nvar _ = Cat{}.Run\n",
    ),
    (
        "dog_test.go",
        "package pets\n\nfunc ExampleDog_Run() { Dog{}.Run() }\n",
    ),
    (
        "tagged.go",
        "//go:build special\n\npackage pets\n\nfunc walk() { Dog{}.Run() }\n",
    ),
    (
        "testdata/app/main.go",
        "package main\n\nimport \"pets\"\n\nfunc main() { pets.Dog{}.Run() }\n",
    ),
];
const CONSUMER: [(&str, &str); 2] = [
    (
        "consumer/go.mod",
        "module consumer\n\ngo 1.22\n\nrequire pets v0.0.0\n\nreplace pets => ..\n",
    ),
    (
        "consumer/main.go",
        "package consumer\n\nimport \"pets\"\n\nvar _ = pets.Dog{}.Run\nvar _ = pets.Cat{}.Run\n",
    ),
];
