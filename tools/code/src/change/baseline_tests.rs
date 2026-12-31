use super::Baseline;

const BEFORE: &str = "src/a.ts(3,5): error TS2304: Cannot find name 'v'.\nsrc/a.ts(9,1): error TS2304: Cannot find name 'v'.\n";

#[test]
fn an_error_that_an_edit_moved_is_not_added() {
    let after = "src/a.ts(5,5): error TS2304: Cannot find name 'v'.\nsrc/a.ts(11,1): error TS2304: Cannot find name 'v'.\n";
    assert_eq!(Baseline::of(BEFORE).added(after), Vec::<String>::new());
}

#[test]
fn an_error_that_lost_its_spelling_hint_with_a_renamed_name_is_not_added() {
    let before = Baseline::of("lib/a.js(3,5): error TS2552: Cannot find name 'Buffer'. Did you mean 'toBuffer'?\n");
    let after = |name: &str| {
        format!(
            "lib/a.js(3,5): error TS2591: Cannot find name '{name}'. Do you need to install type definitions for node? Try `npm i --save-dev @types/node`.\n"
        )
    };
    assert_eq!(before.added(&after("Buffer")), Vec::<String>::new());
    assert_eq!(before.added(&after("process")).len(), 1);
    assert_eq!(
        before.added("lib/a.js(3,5): error TS2304: Cannot find name 'Buffer'.\n"),
        Vec::<String>::new()
    );
}

#[test]
fn a_third_copy_of_an_error_and_an_error_in_another_file_are_added() {
    let after = format!(
        "{BEFORE}src/a.ts(20,1): error TS2304: Cannot find name 'v'.\nsrc/b.ts(1,1): error TS2304: Cannot find name 'v'.\n"
    );
    let added = Baseline::of(BEFORE).added(&after);
    assert_eq!(added.len(), 2, "{added:?}");
}

#[test]
fn a_cargo_error_is_the_same_error_by_its_file_and_words() {
    let printed = "src/lib.rs:3:5: error[E0425]: cannot find value `x` in this scope\n";
    let moved = "src/lib.rs:8:5: error[E0425]: cannot find value `x` in this scope\n";
    assert_eq!(Baseline::of(printed).added(moved), Vec::<String>::new());
    assert_eq!(
        Baseline::of(printed)
            .added("src/main.rs:3:5: error[E0425]: cannot find value `x` in this scope\n")
            .len(),
        1
    );
    assert_eq!(Baseline::default().added(printed).len(), 1);
}

#[test]
fn lines_that_are_no_error_are_never_added() {
    assert_eq!(
        Baseline::default().added(
            "Parse time: 1.4s
warning: unused
"
        ),
        Vec::<String>::new()
    );
}

#[test]
fn an_error_of_a_renamed_file_is_the_same_error_under_its_new_path() {
    let path = |text: &str| code_contract::WorkspacePath::parse(text).expect("a workspace path");
    let renames = std::collections::BTreeMap::from([(path("pkg/token_jwt.py"), path("pkg/jwt.py"))]);
    let error = |file: &str| format!("  /w/{file}:18:11 - error: Expected type arguments (reportMissingTypeArgument)\n");
    let before = Baseline::of(&error("pkg/jwt.py")).moved(&renames);
    assert_eq!(
        before.added(&error("pkg/token_jwt.py")),
        Vec::<String>::new()
    );
    assert_eq!(
        before.added(&error("pkg/other_jwt.py")).len(),
        1,
        "only the renamed file's errors move"
    );
    let go = Baseline::of("./pkg/jwt.py.go:1:1: x\n").moved(&renames);
    assert_eq!(
        go.added("./pkg/jwt.py.go:1:1: x\n"),
        Vec::<String>::new(),
        "a file that only contains the old path keeps its name"
    );
}

#[test]
fn an_error_that_names_a_moved_file_in_its_words_is_the_same_error() {
    let path = |text: &str| code_contract::WorkspacePath::parse(text).expect("a workspace path");
    let renames = std::collections::BTreeMap::from([
        (path("new/a.py"), path("old/a.py")),
        (path("new/b.py"), path("old/b.py")),
    ]);
    let cycle = |folder: &str| {
        format!(
            "  /w/{folder}/a.py:1:1 - error: Cycle detected in import chain /w/{folder}/a.py /w/{folder}/b.py (reportImportCycles)\n"
        )
    };
    let before = Baseline::of(&cycle("old")).moved(&renames);
    assert_eq!(before.added(&cycle("new")), Vec::<String>::new());
}

#[test]
fn an_error_that_names_the_renamed_symbol_is_the_same_error_and_a_new_one_is_not() {
    let error = |name: &str| format!("lib/a.js(3,9): error TS2341: Property '{name}' is private.\n");
    let before = Baseline::of(&error("close")).renaming(Some(("shut".to_owned(), "close".to_owned())));
    assert_eq!(before.added(&error("shut")), Vec::<String>::new());
    assert_eq!(before.added(&error("close")), Vec::<String>::new());
    let twice = format!("{}{}", error("shut"), error("close"));
    assert_eq!(
        before.added(&twice).len(),
        1,
        "one error was there, not two"
    );
    assert_eq!(before.added(&error("shutter")).len(), 1);
}

#[test]
fn an_error_that_names_a_moved_python_module_is_the_same_error() {
    let path = |name: &str| code_contract::WorkspacePath::parse(name).expect("a workspace path");
    let printed = |module: &str| {
        format!(
            "  /w/tests/unit.py:15:18 - error: \"LIMIT\" is not a known attribute of module \"{module}\" (reportAttributeAccessIssue)\n"
        )
    };
    let moves = [
        ("shop/mfa/settings.py", "shop/mfa_app/settings.py"),
        ("shop/mfa/__init__.py", "shop/mfa_app/__init__.py"),
        ("src/pay/card.py", "src/pay/bank.py"),
    ]
    .map(|(from, to)| (path(to), path(from)));
    for (from, to, new) in [
        ("shop.mfa.settings", "shop.mfa_app.settings", 0),
        ("shop.mfa", "shop.mfa_app", 0),
        ("pay.card", "pay.bank", 0),
        ("shop.mfa.settings", "shop.other.settings", 1),
    ] {
        let before = Baseline::of(&printed(from)).moved(&moves.clone().into());
        assert_eq!(before.added(&printed(to)).len(), new, "{from} to {to}");
    }
}
