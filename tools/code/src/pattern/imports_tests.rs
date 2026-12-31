use super::super::engine::{Parse, parse};
use super::super::grammar::Grammar;
use super::Imports;

fn imports(text: &str, grammar: Grammar) -> Imports {
    match parse(text, grammar) {
        Parse::Parsed { tree, .. } => Imports::of(&tree, grammar),
        Parse::Damaged => panic!("the fixture must parse"),
    }
}

#[test]
fn a_rust_use_binds_its_name_to_the_path_before_it() {
    let found = imports("use crate::store::make_store;\n", Grammar::Rust);
    assert_eq!(found.module_of("make_store"), Some("crate::store"));
}

#[test]
fn a_rust_use_list_binds_each_name_and_an_alias_to_the_shared_path() {
    let found = imports(
        "use crate::store::{make_store, Store as S};\n",
        Grammar::Rust,
    );
    assert_eq!(found.module_of("make_store"), Some("crate::store"));
    assert_eq!(found.module_of("S"), Some("crate::store"));
    assert_eq!(found.module_of("Store"), None);
}

#[test]
fn a_rust_glob_import_binds_no_name() {
    let found = imports("use crate::store::*;\n", Grammar::Rust);
    assert_eq!(found.module_of("make_store"), None);
}

#[test]
fn a_typescript_named_import_binds_its_local_name_to_the_specifier() {
    let found = imports(
        "import { makeStore as m, other } from './store';\n",
        Grammar::TypeScript,
    );
    assert_eq!(found.module_of("m"), Some("./store"));
    assert_eq!(found.module_of("other"), Some("./store"));
    assert_eq!(found.module_of("makeStore"), None);
}

#[test]
fn a_typescript_default_and_namespace_imports_bind_their_names_to_the_specifier() {
    let found = imports(
        "import Default from \"./d\";\nimport * as ns from './n';\n",
        Grammar::Tsx,
    );
    assert_eq!(found.module_of("Default"), Some("./d"));
    assert_eq!(found.module_of("ns"), Some("./n"));
}

#[test]
fn a_name_that_a_typescript_file_declares_and_does_not_import_is_declared_here() {
    let found = imports(
        "import { a } from './a';\nconst v = { string: () => 1 };\nfunction run(x: number) { return v.string() + x; }\nclass K {}\n",
        Grammar::TypeScript,
    );
    for name in ["v", "run", "x", "K"] {
        assert!(found.declares(name), "{name}");
        assert_eq!(found.module_of(name), None, "{name}");
    }
    assert!(!found.declares("a"), "an import is not a declaration");
    assert!(!found.declares("string"), "a property is not a declaration");
}
