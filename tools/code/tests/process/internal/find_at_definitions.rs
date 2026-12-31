//! The definitions of the place form of `find` that are not a plain declaration of the workspace: a
//! definition in a file that cannot be parsed is an evidence gap, and a definition in a package is
//! named by its path, outside the workspace.

use ait_core::Outcome;
use code_contract::{Definition, FindAnswer, Gap};

use super::{TSCONFIG, only_definition, open, place, tree};

/// A definition in a file that Code Belt cannot parse is an evidence gap: the answer is incomplete.
#[test]
fn a_definition_in_an_unparseable_file_makes_the_place_incomplete() {
    let workspace = tree(&[
        ("tsconfig.json", TSCONFIG),
        ("bad.ts", "export function wanted(((\n"),
        ("use.ts", "import { wanted } from './bad';\nwanted();\n"),
    ]);
    let code = open(workspace.path());
    let Outcome::Incomplete { value, coverage } = place(&code, "use.ts", 2, 1) else {
        panic!("a definition that cannot be read is not incomplete");
    };
    assert!(matches!(
        value,
        FindAnswer::Place { ref definitions } if definitions.is_empty()
    ));
    assert!(matches!(
        coverage.gaps(),
        [Gap::UnreadableFile { file, .. }] if file.as_str() == "bad.ts"
    ));
}

/// A definition in a package of `node_modules` is named by its path, and it is not dropped.
#[test]
fn a_definition_in_a_package_is_named_by_its_path_outside_the_workspace() {
    let workspace = tree(&[
        ("tsconfig.json", TSCONFIG),
        (
            "node_modules/ext/package.json",
            r#"{ "name": "ext", "types": "index.d.ts" }"#,
        ),
        (
            "node_modules/ext/index.d.ts",
            "export declare function ext(): void;\n",
        ),
        ("use.ts", "import { ext } from 'ext';\next();\n"),
    ]);
    let code = open(workspace.path());
    let Outcome::Answered { value, .. } = place(&code, "use.ts", 2, 1) else {
        panic!("the place in a package is not answered");
    };
    let Definition::Outside { origin, path } = only_definition(&value) else {
        panic!("the package declaration is not named outside the workspace");
    };
    assert_eq!(path, "node_modules/ext/index.d.ts");
    assert_eq!(origin.program.name, "tsrs");
}

#[test]
fn native_expression_and_namespace_targets_do_not_need_a_named_declaration() {
    let workspace = tree(&[
        ("tsconfig.json", TSCONFIG),
        ("expression.ts", "export default {\n    v: 42\n};\n"),
        ("foo.ts", "export const FOO = 42;\n"),
        ("bar.ts", "export * as foo from './foo';\n"),
        (
            "use.ts",
            "import value from './expression';\nimport * as bar from './bar';\nvalue;\nbar.foo;\n",
        ),
    ]);
    let code = open(workspace.path());
    for (line, column, file, end_line, end_column) in [(3, 1, "expression.ts", 3, 3), (4, 5, "foo.ts", 2, 1)] {
        let outcome = place(&code, "use.ts", line, column);
        let Outcome::Answered { value, coverage } = outcome else {
            panic!("native target is not answered: {outcome:?}");
        };
        assert_eq!(coverage.population, 1);
        let definition = serde_json::to_value(only_definition(&value)).unwrap();
        assert_eq!(definition["kind"], "workspace_target");
        assert_eq!(
            definition["range"],
            serde_json::json!({
                "file": file, "start": {"line": 1, "column": 1},
                "end": {"line": end_line, "column": end_column}
            })
        );
        assert_eq!(definition["origin"]["source"], "language_provider");
        assert_eq!(definition["origin"]["program"]["name"], "tsrs");
        assert!(definition.get("found").is_none());
    }
}
