//! The files that the compiler lists for a project, with the bytes that the compiler printed.

use std::path::Path;

use code_contract::WorkspacePath;

use super::owned_files;

#[test]
fn a_listing_that_is_not_utf8_refuses_rather_than_renaming_a_file() {
    let stdout = b"/ws/src/caf\xE9.ts\n/ws/src/ok.ts\n".to_vec();
    assert!(owned_files(Path::new("/ws"), &["tsc".to_owned()], stdout).is_err());
}

#[test]
fn a_file_inside_the_workspace_that_is_no_workspace_path_refuses() {
    let stdout = b"/ws/src/../escape.ts\n".to_vec();
    assert!(owned_files(Path::new("/ws"), &["tsc".to_owned()], stdout).is_err());
}

#[test]
fn a_file_outside_the_workspace_is_a_library_and_is_not_owned() {
    let stdout = b"/usr/lib/typescript/lib.d.ts\n/ws/src/ok.ts\n".to_vec();
    let Ok(owned) = owned_files(Path::new("/ws"), &["tsc".to_owned()], stdout) else {
        panic!("a library outside the workspace must not refuse the change");
    };
    let names: Vec<&str> = owned.iter().map(WorkspacePath::as_str).collect();
    assert_eq!(names, ["src/ok.ts"]);
}

#[test]
fn a_project_config_is_checked_beside_the_sources_and_other_json_is_not() {
    let root = Path::new("/ws");
    let checked = |name: &str| super::is_checked_beside_sources(root, &WorkspacePath::parse(name).expect("a workspace path"));
    assert!(checked(".nuxt/tsconfig.app.json"));
    assert!(checked("tsconfig.json"));
    assert!(checked("web/jsconfig.json"));
    assert!(!checked("package.json"));
    assert!(!checked("src/tsconfig.ts"));
}
