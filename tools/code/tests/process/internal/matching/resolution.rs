//! Import resolution: a captured name is kept when it resolves to the required module, excluded when
//! it resolves elsewhere, and a gap when the file does not import it.

use ait_core::Outcome;
use code_contract::{Gap, LanguageName, ModulePath};

use super::{answered, ask, pattern, workspace};

#[test]
fn a_capture_that_resolves_to_the_required_module_is_kept_with_that_module() {
    let root = workspace(&[(
        "src/main.rs",
        "use crate::store::make_store;\nfn run() {\n    make_store();\n}\n",
    )]);
    let value = answered(ask(
        &root,
        pattern(LanguageName::Rust, "$FUNC()", &[("FUNC", "crate::store")]),
        None,
    ));
    let texts: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.captures[0].text.as_str())
        .collect();
    assert_eq!(texts, ["make_store"]);
    let modules: Vec<Option<&str>> = value
        .matches
        .iter()
        .map(|found| found.captures[0].module.as_ref().map(ModulePath::as_str))
        .collect();
    assert_eq!(modules, [Some("crate::store")]);
}

#[test]
fn a_capture_that_resolves_to_another_module_is_not_a_match() {
    let root = workspace(&[(
        "src/main.rs",
        "use crate::other::make_store;\nfn run() { make_store(); }\n",
    )]);
    let value = answered(ask(
        &root,
        pattern(LanguageName::Rust, "$FUNC()", &[("FUNC", "crate::store")]),
        None,
    ));
    assert_eq!(value.matches, []);
    assert_eq!(value.searched.len(), 1);
}

#[test]
fn a_required_capture_that_the_file_does_not_import_is_a_gap_at_its_place() {
    let root = workspace(&[("src/main.rs", "fn run() { make_store(); }\n")]);
    let outcome = ask(
        &root,
        pattern(LanguageName::Rust, "$FUNC()", &[("FUNC", "crate::store")]),
        None,
    );
    let Outcome::Incomplete { value, coverage } = outcome else {
        panic!("expected an incomplete answer, found {outcome:?}");
    };
    assert_eq!(value.matches, []);
    let gaps = coverage.gaps().to_vec();
    assert!(matches!(
        gaps.as_slice(),
        [Gap::NoVerdict { file, at, .. }]
            if file.as_str() == "src/main.rs"
                && at.len() == 1
                && at[0].line.get() == 1
                && at[0].column.get() == 12
    ));
}

#[test]
fn the_places_of_one_file_that_name_an_unimported_capture_are_one_gap() {
    let root = workspace(&[
        (
            "src/main.rs",
            "fn run() { make_store(); other(); make_store(); }\n",
        ),
        ("src/second.rs", "fn again() { make_store(); }\n"),
    ]);
    let outcome = ask(
        &root,
        pattern(LanguageName::Rust, "$FUNC()", &[("FUNC", "crate::store")]),
        None,
    );
    let Outcome::Incomplete { coverage, .. } = outcome else {
        panic!("expected an incomplete answer, found {outcome:?}");
    };
    let places: Vec<(String, usize)> = coverage
        .gaps()
        .iter()
        .map(|gap| match gap {
            Gap::NoVerdict { file, at, .. } => (file.as_str().to_owned(), at.len()),
            other => panic!("expected a gap without a verdict, found {other:?}"),
        })
        .collect();
    assert_eq!(
        places,
        [
            ("src/main.rs".to_owned(), 3),
            ("src/second.rs".to_owned(), 1)
        ]
    );
}

#[test]
fn a_typescript_import_resolves_by_its_specifier() {
    let root = workspace(&[(
        "src/app.ts",
        "import { makeStore } from './store';\nmakeStore(1);\n",
    )]);
    let value = answered(ask(
        &root,
        pattern(LanguageName::TypeScript, "$FN(1)", &[("FN", "./store")]),
        None,
    ));
    let texts: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.line.as_str())
        .collect();
    assert_eq!(texts, ["makeStore(1);"]);
    assert_eq!(
        value.matches[0].captures[0]
            .module
            .as_ref()
            .map(ModulePath::as_str),
        Some("./store")
    );
}

#[test]
fn a_python_call_whose_function_is_imported_from_the_module_is_kept_and_another_is_a_gap() {
    let root = workspace(&[(
        "app/main.py",
        "from store import make_store\n\n\ndef run():\n    make_store(1)\n    other(2)\n",
    )]);
    let outcome = ask(
        &root,
        pattern(LanguageName::Python, "$FUNC($ARG)", &[("FUNC", "store")]),
        None,
    );
    let Outcome::Incomplete { value, coverage } = outcome else {
        panic!("expected an incomplete answer, found {outcome:?}");
    };
    let lines: Vec<&str> = value
        .matches
        .iter()
        .map(|found| found.line.as_str())
        .collect();
    assert_eq!(lines, ["    make_store(1)"]);
    let func = value.matches[0]
        .captures
        .iter()
        .find(|capture| capture.name.as_str() == "FUNC")
        .expect("the FUNC capture");
    assert_eq!(func.text.as_str(), "make_store");
    assert_eq!(func.module.as_ref().map(ModulePath::as_str), Some("store"));
    assert!(matches!(
        coverage.gaps(),
        [Gap::NoVerdict { file, .. }] if file.as_str() == "app/main.py"
    ));
}

#[test]
fn a_declaration_module_requirement_accepts_an_unnamed_native_target_in_that_module() {
    let root = workspace(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"module":"esnext","moduleResolution":"bundler","target":"es2022"}}"#,
        ),
        ("expression.ts", "export default () => 42;\n"),
        ("use.ts", "import run from './expression';\nrun();\n"),
    ]);
    let requirement = code_contract::CaptureRequirement {
        capture: code_contract::CaptureName::parse("FN").unwrap(),
        module: ModulePath::parse("expression.ts").unwrap(),
        declaration: true,
    };
    let pattern = code_contract::Pattern::new(LanguageName::TypeScript, "$FN()", vec![requirement]).unwrap();
    let answer = answered(ask(&root, pattern, Some("use.ts")));
    assert_eq!(answer.matches.len(), 1);
    assert_eq!(
        answer.matches[0].captures[0]
            .module
            .as_ref()
            .map(ModulePath::as_str),
        Some("expression.ts")
    );
}
