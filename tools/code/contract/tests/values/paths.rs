use super::support::{at, path, span};
use code_contract::{Position, Span, WorkspacePath, WorkspacePathError};
use serde_json::json;

#[test]
fn a_path_inside_the_workspace_is_read_and_kept_as_it_is() {
    for text in [
        "a.ts",
        "src/mail.ts",
        "tools/code/src/bin/code.rs",
        "a b/ü.ts",
        ".github/x.yml",
        "a..b/c",
    ] {
        assert_eq!(path(text).as_str(), text);
        assert_eq!(path(text).to_string(), text);
    }
}

#[test]
fn a_text_that_could_leave_the_workspace_is_refused_with_its_reason() {
    let cases = [
        ("", WorkspacePathError::Empty),
        ("/etc/passwd", WorkspacePathError::Absolute),
        ("..", WorkspacePathError::ForbiddenPart),
        ("../secrets", WorkspacePathError::ForbiddenPart),
        ("src/../../secrets", WorkspacePathError::ForbiddenPart),
        ("src/./mail.ts", WorkspacePathError::ForbiddenPart),
        ("src//mail.ts", WorkspacePathError::ForbiddenPart),
        ("src/", WorkspacePathError::ForbiddenPart),
        ("src\\mail.ts", WorkspacePathError::ForbiddenCharacter),
        ("src/ma\0il.ts", WorkspacePathError::ForbiddenCharacter),
    ];
    for (text, reason) in cases {
        assert_eq!(WorkspacePath::parse(text), Err(reason), "{text:?}");
    }
    let said = serde_json::from_value::<WorkspacePath>(json!("../secrets"))
        .expect_err("the wire form keeps the rule")
        .to_string();
    assert_eq!(
        said,
        "a path inside the workspace has no empty part and no part . or .."
    );
}

#[test]
fn a_line_and_a_column_start_at_one() {
    assert_eq!(
        serde_json::to_value(at(2, 17)).expect("json"),
        json!({ "line": 2, "column": 17 })
    );
    for wire in [
        json!({ "line": 0, "column": 1 }),
        json!({ "line": 1, "column": 0 }),
        json!({ "line": 1 }),
        json!({ "line": 1, "column": 1, "offset": 9 }),
    ] {
        assert!(
            serde_json::from_value::<Position>(wire.clone()).is_err(),
            "{wire} was read as a position"
        );
    }
    // A position orders by line first, and then by column.
    assert!([at(1, 9), at(2, 1), at(2, 17), at(10, 1)].is_sorted());
}

#[test]
fn a_span_that_ends_at_or_before_its_start_is_refused_by_the_constructor_and_on_the_wire() {
    let file = path("src/mail.ts");
    assert!(Span::new(file.clone(), at(2, 17), at(2, 18)).is_ok());
    assert!(Span::new(file.clone(), at(2, 17), at(3, 1)).is_ok());
    for end in [at(2, 17), at(2, 16), at(1, 40)] {
        assert_eq!(
            Span::new(file.clone(), at(2, 17), end),
            Err(format!(
                "a span in src/mail.ts ends at {end}, which is not after its start at 2:17"
            ))
        );
    }
    let said = serde_json::from_value::<Span>(json!({
        "file": "src/mail.ts",
        "start": { "line": 2, "column": 17 },
        "end": { "line": 2, "column": 17 },
    }))
    .expect_err("the wire form keeps the rule")
    .to_string();
    assert_eq!(
        said,
        "a span in src/mail.ts ends at 2:17, which is not after its start at 2:17"
    );
}

#[test]
fn a_span_has_this_form_on_the_wire_and_reads_back() {
    let greet = span("packages/core/src/named.ts", 2, 17, 5);
    let wire = json!({
        "file": "packages/core/src/named.ts",
        "start": { "line": 2, "column": 17 },
        "end": { "line": 2, "column": 22 },
    });
    assert_eq!(serde_json::to_value(&greet).expect("json"), wire);
    assert_eq!(
        serde_json::from_value::<Span>(wire).expect("reads back"),
        greet
    );
    assert_eq!(greet.to_string(), "packages/core/src/named.ts:2:17");
    assert_eq!((greet.start(), greet.end()), (at(2, 17), at(2, 22)));
}
