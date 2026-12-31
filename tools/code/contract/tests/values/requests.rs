use super::fixtures::{declaration_of_greet, request};
use super::support::{name, number, path};
use code_contract::{CodeSymbol, FactSource, Refs, Selector, SyntaxReason};
use serde_json::json;

#[test]
fn syntax_fact_sources_keep_their_reason_on_the_wire() {
    let source = FactSource::Syntax { reason: SyntaxReason::FileOutsideLoadedProject };
    let wire = serde_json::to_value(source).expect("serialize source");
    assert_eq!(
        wire,
        json!({"kind":"syntax","reason":"file_outside_loaded_project"})
    );
    assert_eq!(
        serde_json::from_value::<FactSource>(wire).expect("read source"),
        source
    );
}

#[test]
fn a_symbol_has_at_least_one_declaration() {
    let greet = CodeSymbol::new(name(&["greet"]), vec![declaration_of_greet()]).expect("a symbol");
    assert_eq!(greet.name(), &name(&["greet"]));
    assert_eq!(greet.declarations(), [declaration_of_greet()]);
    assert_eq!(
        CodeSymbol::new(name(&["Mailer", "send"]), Vec::new()),
        Err("the symbol Mailer.send has no declaration".to_owned())
    );
    let said = serde_json::from_value::<CodeSymbol>(json!({ "name": ["greet"], "declarations": [] }))
        .expect_err("the wire form keeps the rule")
        .to_string();
    assert_eq!(said, "the symbol greet has no declaration");
}

#[test]
fn a_request_has_this_form_on_the_wire() {
    let wire = json!({
        "target": {
            "kind": "symbol",
            "file": "packages/core/src/named.ts",
            "name": ["greet"],
            "line": null,
        },
        "usage": null,
        "depth": null,
    });
    assert_eq!(serde_json::to_value(request()).expect("json"), wire);
    assert_eq!(
        serde_json::from_value::<Refs>(wire).expect("reads back"),
        request()
    );

    let with_a_line = json!({
        "target": { "kind": "symbol", "file": "src/mail.ts", "name": ["Mailer", "send"], "line": 12 },
    });
    assert_eq!(
        serde_json::from_value::<Refs>(with_a_line).expect("a request"),
        Refs {
            expect: None,
            target: Selector::Symbol { file: path("src/mail.ts"), name: name(&["Mailer", "send"]), line: Some(number(12)) },
            usage: None,
            depth: None,
        }
    );
}

#[test]
fn a_request_that_is_not_well_formed_is_refused_when_it_is_read() {
    for (why, wire) in [
        (
            "an unknown expectation value",
            json!({ "target": { "kind": "symbol", "file": "a.ts", "name": ["a"], "line": null }, "expect": "nothing" }),
        ),
        (
            "an unknown field in the selector",
            json!({ "target": { "kind": "symbol", "file": "a.ts", "name": ["a"], "line": null, "column": 3 } }),
        ),
        (
            "an unknown kind of selector",
            json!({ "target": { "kind": "everything" } }),
        ),
        (
            "a file outside the workspace",
            json!({ "target": { "kind": "symbol", "file": "../a.ts", "name": ["a"], "line": null } }),
        ),
        (
            "a line 0",
            json!({ "target": { "kind": "symbol", "file": "a.ts", "name": ["a"], "line": 0 } }),
        ),
        ("no target", json!({})),
    ] {
        assert!(
            serde_json::from_value::<Refs>(wire).is_err(),
            "{why} was read as a request"
        );
    }
}
