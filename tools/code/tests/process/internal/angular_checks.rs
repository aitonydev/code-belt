use std::fs;

use code_contract::{ChangeGap, WorkspacePath};

use super::{checks, is_checked_template};

fn file(name: &str) -> WorkspacePath {
    WorkspacePath::parse(name).expect("a workspace file")
}

fn workspace(manifest: &str, ngc: bool) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("a workspace");
    fs::write(root.path().join("package.json"), manifest).expect("a manifest");
    if ngc {
        fs::create_dir_all(root.path().join("node_modules/.bin")).expect("a bin folder");
        fs::write(root.path().join("node_modules/.bin/ngc"), "").expect("a compiler");
    }
    root
}

const ANGULAR: &str = r#"{ "dependencies": { "@angular/core": "^22.2.0" } }"#;

#[test]
fn an_angular_workspace_checks_each_project_with_its_installed_angular_compiler() {
    let root = workspace(ANGULAR, true);
    let (commands, gap) = checks(
        root.path(),
        &[file("tsconfig.app.json"), file("tsconfig.spec.json")],
    );
    let ngc = root
        .path()
        .join("node_modules/.bin/ngc")
        .display()
        .to_string();
    assert_eq!(
        commands,
        [
            [
                ngc.as_str(),
                "-p",
                "./tsconfig.app.json",
                "--noEmit",
                "--pretty",
                "false"
            ],
            [
                ngc.as_str(),
                "-p",
                "./tsconfig.spec.json",
                "--noEmit",
                "--pretty",
                "false"
            ],
        ]
    );
    assert!(gap.is_none());
}

#[test]
fn an_angular_workspace_without_its_compiler_names_the_unchecked_templates() {
    let root = workspace(ANGULAR, false);
    let (commands, gap) = checks(root.path(), &[file("tsconfig.json")]);
    assert_eq!(commands, Vec::<Vec<String>>::new());
    assert!(
        matches!(gap, Some(ChangeGap::CheckerFallback { wanted, used, reason })
            if wanted == "ngc" && used == "tsrs" && reason.contains("node_modules/.bin/ngc")),
    );
}

#[test]
fn a_workspace_without_angular_adds_no_check_and_checks_no_markup() {
    let root = workspace(r#"{ "dependencies": { "react": "19" } }"#, true);
    let (commands, gap) = checks(root.path(), &[file("tsconfig.json")]);
    assert_eq!(commands, Vec::<Vec<String>>::new());
    assert!(gap.is_none());
    assert!(!is_checked_template(
        root.path(),
        &file("src/app.component.html")
    ));
}

#[test]
fn only_markup_of_an_angular_workspace_is_a_checked_template() {
    let root = workspace(ANGULAR, true);
    assert!(is_checked_template(
        root.path(),
        &file("src/app/app.component.html")
    ));
    assert!(!is_checked_template(
        root.path(),
        &file("src/app/app.component.ts")
    ));
    assert!(!is_checked_template(
        root.path(),
        &file("src/app/app.component.css")
    ));
}

#[test]
fn a_manifest_that_only_mentions_angular_outside_its_dependencies_is_not_angular() {
    let mention = r#"{ "overrides": { "@angular/core": "22" }, "dependencies": { "react": "19" } }"#;
    let root = workspace(mention, true);
    let (commands, gap) = checks(root.path(), &[file("tsconfig.json")]);
    assert_eq!(commands, Vec::<Vec<String>>::new());
    assert!(gap.is_none());
    let development = workspace(r#"{ "devDependencies": { "@angular/core": "22" } }"#, true);
    assert!(is_checked_template(
        development.path(),
        &file("src/app.component.html")
    ));
}
