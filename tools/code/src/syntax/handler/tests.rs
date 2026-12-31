use code_contract::WorkspacePath;

use super::{Handler, Handlers};

fn handler(text: &str, tag: &str) -> Option<Handler> {
    let file = WorkspacePath::parse("server/activity.ts").expect("a path");
    Handlers::of(text, &file).at(text.find(tag)?).cloned()
}

fn parameter_of(text: &str, tag: &str) -> Option<String> {
    match handler(text, tag)? {
        Handler::Parameter(range) => Some(text[range].to_owned()),
        Handler::Unnamed => None,
    }
}

#[test]
fn a_tag_key_or_tag_string_names_the_parameter_of_its_handler() {
    let keyed = "x.pipe(Effect.catchTags({ NotFound: (error) => Effect.succeed(error.reason) }))";
    assert_eq!(parameter_of(keyed, "NotFound").as_deref(), Some("error"));
    let quoted = "x.pipe(Effect.catchTags({ \"NotFound\": function (missing) { return missing } }))";
    assert_eq!(parameter_of(quoted, "NotFound").as_deref(), Some("missing"));
    let argument = "x.pipe(Effect.catchTag(\"NotFound\", (cause) => Effect.void))";
    assert_eq!(parameter_of(argument, "NotFound").as_deref(), Some("cause"));
}

#[test]
fn a_key_or_string_without_a_handler_names_nothing() {
    assert_eq!(
        parameter_of("const tags = { NotFound: 1 }", "NotFound"),
        None
    );
    assert_eq!(parameter_of("log(\"NotFound\", detail)", "NotFound"), None);
    assert_eq!(
        handler("map({ [NotFound]: (e) => e })", "NotFound"),
        None,
        "a computed key is not a tag"
    );
}

#[test]
fn a_handler_without_one_named_parameter_carries_no_type() {
    assert_eq!(
        handler("catchTags({ NotFound: () => fallback })", "NotFound"),
        Some(Handler::Unnamed)
    );
    assert_eq!(
        handler(
            "catchTags({ NotFound: ({ reason }) => reason })",
            "NotFound"
        ),
        Some(Handler::Unnamed)
    );
    assert_eq!(
        handler("test(\"NotFound\", () => {})", "NotFound"),
        None,
        "a string beside a function without a parameter is a title, not a tag"
    );
}
