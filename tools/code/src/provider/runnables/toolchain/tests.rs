use code_contract::{RunnableKind, WorkspacePath};

use super::runnables;
use crate::workspace::{Occurrence, occurrence_at};

fn declared(text: &str, names: &[&str]) -> Vec<Occurrence> {
    names
        .iter()
        .map(|name| {
            let start = text
                .find(&format!("{name}("))
                .or_else(|| text.find(&format!("class {name}")).map(|at| at + 6));
            let start = start.expect("the name is declared");
            occurrence_at(text, start, start + name.len()).expect("an occurrence")
        })
        .collect()
}

fn labels(file: &str, text: &str, names: &[&str]) -> Vec<(String, RunnableKind)> {
    let file = WorkspacePath::parse(file).expect("a workspace path");
    runnables(&file, text, &declared(text, names))
        .into_iter()
        .map(|runnable| (runnable.label.to_string(), runnable.kind))
        .collect()
}

#[test]
fn go_runs_main_of_package_main_init_and_the_tests_of_a_test_file() {
    let main = "package main\n\nfunc init() {}\n\nfunc main() {}\n\nfunc helper() {}\n";
    assert_eq!(
        labels("cmd/hello.go", main, &["init", "main", "helper"]),
        [
            ("Go package initialisation".to_owned(), RunnableKind::Go),
            ("go run".to_owned(), RunnableKind::Go)
        ]
    );
    let tests =
        "package lib\n\nfunc TestParse(t *testing.T) {}\n\nfunc BenchmarkParse(b *testing.B) {}\n\nfunc testHelper() {}\n";
    assert_eq!(
        labels(
            "lib/parse_test.go",
            tests,
            &["TestParse", "BenchmarkParse", "testHelper"]
        ),
        [
            ("go test".to_owned(), RunnableKind::Go),
            ("go test".to_owned(), RunnableKind::Go)
        ]
    );
}

#[test]
fn a_main_outside_package_main_and_a_test_outside_a_test_file_are_not_run() {
    let library = "package lib\n\nfunc main() {}\n\nfunc TestParse() {}\n";
    assert_eq!(labels("lib/parse.go", library, &["main", "TestParse"]), []);
}

#[test]
fn java_runs_a_main_method_and_the_class_that_holds_it() {
    let text = "class App {\n    public static void main(String[] args) {}\n    void other() {}\n}\n";
    assert_eq!(
        labels("src/App.java", text, &["App", "main", "other"]),
        [
            ("java main".to_owned(), RunnableKind::Java),
            ("java main".to_owned(), RunnableKind::Java)
        ]
    );
    let plain = "class Plain {\n    void run() {}\n}\n";
    assert_eq!(labels("src/Plain.java", plain, &["Plain", "run"]), []);
}
