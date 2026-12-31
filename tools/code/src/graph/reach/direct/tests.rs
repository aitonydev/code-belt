use std::collections::BTreeSet;

use code_contract::WorkspacePath;

use super::may_bind;

fn binds(text: &str, names: &[&str]) -> bool {
    let file = WorkspacePath::parse("app/main.ts").expect("a workspace path");
    let names = names
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<BTreeSet<_>>();
    may_bind(&file, text, "./lib", &names)
}

#[test]
fn a_source_phase_import_of_the_module_may_bind_the_target_and_a_named_import_of_another_name_cannot() {
    assert!(binds("import source wasm from \"./lib\";\n", &["target"]));
    assert!(!binds("import { other } from \"./lib\";\n", &["target"]));
}
