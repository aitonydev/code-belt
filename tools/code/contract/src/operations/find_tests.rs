//! The wire of `find`: each form of the request, and the requests that name both forms or neither.
use super::Find;

fn decode(text: &str) -> Result<Find, serde_json::Error> {
    serde_json::from_str(text)
}

#[test]
fn a_name_request_decodes_to_the_name_form() {
    // A name travels as its parts: Mailer.send is ["Mailer", "send"].
    let request = decode(r#"{"kind":"name","name":["Mailer","send"]}"#).expect("a name request");
    assert_eq!(
        serde_json::to_value(&request).expect("encodes"),
        serde_json::json!({"kind": "name", "name": ["Mailer", "send"]})
    );
    assert!(
        decode(r#"{"kind":"name","name":"Mailer.send"}"#).is_err(),
        "a name is not one string"
    );
}

#[test]
fn a_place_request_decodes_to_the_place_form() {
    let request = decode(r#"{"kind":"place","file":"src/mail.ts","at":{"line":12,"column":9}}"#).expect("a place request");
    assert_eq!(
        serde_json::to_value(&request).expect("encodes"),
        serde_json::json!({"kind": "place", "file": "src/mail.ts", "at": {"line": 12, "column": 9}})
    );
}

#[test]
fn a_request_that_names_both_forms_or_neither_is_refused() {
    let both = decode(r#"{"kind":"name","name":"x","file":"src/a.ts","at":{"line":1,"column":1}}"#);
    assert!(both.is_err(), "a name request with a place is refused");
    let neither = decode(r#"{"kind":"place","file":"src/a.ts"}"#);
    assert!(
        neither.is_err(),
        "a place request without its position is refused"
    );
    let untagged = decode(r#"{"name":"x"}"#);
    assert!(untagged.is_err(), "a request without its form is refused");
}

#[test]
fn a_place_refuses_a_zero_line_or_column() {
    let zero_line = decode(r#"{"kind":"place","file":"src/a.ts","at":{"line":0,"column":1}}"#);
    assert!(zero_line.is_err(), "line 0 is not a place");
    let zero_column = decode(r#"{"kind":"place","file":"src/a.ts","at":{"line":1,"column":0}}"#);
    assert!(zero_column.is_err(), "column 0 is not a place");
}

#[test]
fn a_native_workspace_target_keeps_empty_geometry_without_a_declaration() {
    let wire = serde_json::json!({
        "kind": "workspace_target",
        "origin": {"source": "language_provider", "program": {"name": "native", "version": "1"}},
        "range": {"file": "source.ts", "start": {"line": 1, "column": 1}, "end": {"line": 1, "column": 1}}
    });
    let target: super::Definition = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(target).unwrap(), wire);
    let mut reversed = wire;
    reversed["range"]["start"]["column"] = 2.into();
    assert!(serde_json::from_value::<super::Definition>(reversed).is_err());
}
