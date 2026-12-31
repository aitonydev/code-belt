use clap::Parser;
use code_contract::{Position, Selector, Span, SymbolName, WorkspacePath};

use super::{Arguments, Operation, span, symbol};
use crate::cli::command::Change;

/// `can-delete` is no operation of its own: it asks `refs` and expects no reference. The
/// surface faults hold the grammar, the commands of the contract and their help sentences.
#[test]
fn the_command_line_keeps_the_grammar_and_follows_the_contract() {
    let commands = ait_cli::commands::<Arguments>();
    assert_eq!(
        commands.get(1).map(String::as_str),
        Some("code-belt can-delete")
    );
    assert_eq!(
        ait_cli::surface_faults::<Arguments>(&super::tool()),
        Vec::<String>::new()
    );
}

#[test]
fn a_span_reads_one_character_or_an_inclusive_range() {
    let point = span("src/lib.rs:12:4").expect("a point span");
    assert_eq!(
        point,
        Span::new(
            WorkspacePath::parse("src/lib.rs").expect("a path"),
            Position {
                line: std::num::NonZeroU32::new(12).expect("line"),
                column: std::num::NonZeroU32::new(4).expect("column"),
            },
            Position {
                line: std::num::NonZeroU32::new(12).expect("line"),
                column: std::num::NonZeroU32::new(5).expect("column"),
            },
        )
        .expect("a valid span")
    );
    let range = span("src/lib.rs:12:4-13:2").expect("a range");
    assert_eq!(range.end().line.get(), 13);
    assert_eq!(range.end().column.get(), 3);
    assert!(span("src/lib.rs:12:4-11:2").is_err());
}

#[test]
fn a_symbol_is_a_path_and_a_name_with_one_or_more_parts() {
    let parts = |text: &str| {
        symbol(text).map(|symbol| {
            (
                symbol.file.as_str().to_owned(),
                symbol.name.parts().to_vec(),
            )
        })
    };
    assert_eq!(
        parts("src/mail.ts#Mailer"),
        Ok(("src/mail.ts".to_owned(), vec!["Mailer".to_owned()]))
    );
    assert_eq!(
        parts("app/[id]/page.tsx#Mailer.send"),
        Ok((
            "app/[id]/page.tsx".to_owned(),
            vec!["Mailer".to_owned(), "send".to_owned()]
        ))
    );
    for not_a_symbol in [
        "src/mail.ts",
        "#Mailer",
        "/src/mail.ts#Mailer",
        "../mail.ts#Mailer",
        "src/mail.ts#",
        "src/mail.ts#Mailer..send",
    ] {
        assert!(symbol(not_a_symbol).is_err(), "{not_a_symbol}");
    }
}

#[test]
fn change_delete_accepts_a_symbol_or_a_whole_file() {
    let symbol = Arguments::try_parse_from([
        "code",
        "change",
        "delete",
        "src/lib.rs#helper",
        "--line",
        "12",
    ])
    .expect("a symbol target");
    let Operation::Change(Change::Delete(symbol)) = symbol.operation else {
        panic!("the command is change delete");
    };
    assert_eq!(
        symbol.target,
        Selector::Symbol {
            file: WorkspacePath::parse("src/lib.rs").expect("a path"),
            name: SymbolName::new(vec!["helper".to_owned()]).expect("a name"),
            line: None,
        }
    );

    let file = Arguments::try_parse_from(["code-belt", "change", "delete", "src/lib.rs"]).expect("a whole file target");
    let Operation::Change(Change::Delete(file)) = file.operation else {
        panic!("the command is change delete");
    };
    assert_eq!(
        file.target,
        Selector::File { file: WorkspacePath::parse("src/lib.rs").expect("a path") }
    );
}

#[test]
fn the_arguments_become_the_target_and_a_malformed_symbol_never_reaches_the_tool() {
    let arguments = Arguments::try_parse_from([
        "code",
        "can-delete",
        "src/mail.ts#Mailer.send",
        "--line",
        "12",
        "--workspace",
        "/work/app",
    ])
    .expect("a well-formed command");
    let Operation::CanDelete(target) = arguments.operation else {
        panic!("the operation is can-delete");
    };
    assert_eq!(
        target
            .targets
            .selectors
            .first()
            .cloned()
            .expect("one target"),
        Selector::Symbol {
            file: WorkspacePath::parse("src/mail.ts").expect("a path"),
            name: SymbolName::new(vec!["Mailer".to_owned(), "send".to_owned()]).expect("a name"),
            line: None,
        }
    );
    assert_eq!(target.line.map(std::num::NonZeroU32::get), Some(12));
    assert_eq!(
        target.targets.workspace.workspace.as_deref(),
        Some(std::path::Path::new("/work/app"))
    );
    for malformed in [
        vec!["code-belt", "refs", "../src/mail.ts"],
        vec!["code-belt", "refs", "src/mail.ts#Mailer", "--line", "0"],
        vec!["code-belt", "refs"],
    ] {
        assert!(
            Arguments::try_parse_from(&malformed).is_err(),
            "{malformed:?}"
        );
    }
}
