use code_contract::{CrossingSource, WorkspacePath};

use super::{Guard, find};

fn file() -> WorkspacePath {
    WorkspacePath::parse("src/read.ts").expect("a workspace path")
}

/// The crossings of `text`, each as its source text, source and guard.
fn crossings(text: &str) -> Vec<(String, CrossingSource, Guard)> {
    find(text, &file())
        .expect("a parsed text")
        .0
        .into_iter()
        .map(|crossing| {
            (
                text[usize::try_from(crossing.start).expect("an offset")..usize::try_from(crossing.end).expect("an offset")]
                    .to_owned(),
                crossing.source,
                crossing.guard,
            )
        })
        .collect()
}

#[test]
fn a_parse_of_json_with_no_validator_or_cast_is_unchecked() {
    assert_eq!(
        crossings("const data = JSON.parse(text);"),
        [(
            "JSON.parse(text)".to_owned(),
            CrossingSource::JsonParse,
            Guard::Unchecked
        )]
    );
}

#[test]
fn a_validator_method_name_leaves_runtime_validation_unqualified() {
    assert_eq!(
        crossings("const config = schema.parse(JSON.parse(text));"),
        [(
            "JSON.parse(text)".to_owned(),
            CrossingSource::JsonParse,
            Guard::UnqualifiedValidation
        )]
    );
}

#[test]
fn a_parse_of_json_under_a_cast_is_asserted() {
    assert_eq!(
        crossings("const config = JSON.parse(text) as Config;"),
        [(
            "JSON.parse(text)".to_owned(),
            CrossingSource::JsonParse,
            Guard::Asserted
        )]
    );
}

#[test]
fn local_json_and_process_bindings_are_not_global_sources() {
    assert_eq!(
        crossings(
            "const JSON = { parse: (value: number) => value };\n\
             const process = { env: { PORT: \"8080\" } };\n\
             export const number = JSON.parse(2) as number;\n\
             export const port = process.env.PORT as string;"
        ),
        Vec::new()
    );
}

#[test]
fn a_parameter_named_process_is_not_a_global_source() {
    assert_eq!(
        crossings("function read(process: { env: { PORT: string } }) { return process.env.PORT; }"),
        Vec::new()
    );
}

#[test]
fn a_shadow_in_a_nested_scope_does_not_hide_outer_global_sources() {
    assert_eq!(
        crossings(
            "const value = JSON.parse(text);\n\
             const port = process.env.PORT;\n\
             function read(JSON: { parse(value: string): unknown }, process: { env: { PORT: string } }) {\n\
                 return [JSON.parse(text), process.env.PORT];\n\
             }"
        ),
        [
            (
                "JSON.parse(text)".to_owned(),
                CrossingSource::JsonParse,
                Guard::Unchecked
            ),
            (
                "process.env.PORT".to_owned(),
                CrossingSource::EnvironmentVariable,
                Guard::Unchecked
            )
        ]
    );
}

#[test]
fn an_imported_node_process_is_still_an_environment_source() {
    assert_eq!(
        crossings("import process from \"node:process\"; const port = process.env.PORT;"),
        [(
            "process.env.PORT".to_owned(),
            CrossingSource::EnvironmentVariable,
            Guard::Unchecked
        )]
    );
}

#[test]
fn an_awaited_response_body_reads_at_the_call_and_a_validator_takes_it_through_the_await() {
    assert_eq!(
        crossings("const body = await res.json();"),
        [(
            "res.json()".to_owned(),
            CrossingSource::ResponseJson,
            Guard::Unchecked
        )]
    );
    assert_eq!(
        crossings("const body = schema.parse(await res.json());"),
        [(
            "res.json()".to_owned(),
            CrossingSource::ResponseJson,
            Guard::UnqualifiedValidation
        )]
    );
    assert_eq!(
        crossings("const body = (await res.json()) as Body;"),
        [(
            "res.json()".to_owned(),
            CrossingSource::ResponseJson,
            Guard::Asserted
        )]
    );
}

#[test]
fn an_environment_variable_read_is_a_crossing_and_a_validator_can_take_it() {
    assert_eq!(
        crossings("const port = process.env.PORT;"),
        [(
            "process.env.PORT".to_owned(),
            CrossingSource::EnvironmentVariable,
            Guard::Unchecked
        )]
    );
    assert_eq!(
        crossings("const port = schema.parse(process.env.PORT);"),
        [(
            "process.env.PORT".to_owned(),
            CrossingSource::EnvironmentVariable,
            Guard::UnqualifiedValidation
        )]
    );
}

#[test]
fn a_json_method_with_an_argument_and_a_plain_call_are_not_crossings() {
    assert_eq!(
        crossings("const x = encoder.json(1); const y = render(text);"),
        Vec::new()
    );
}

#[test]
fn a_text_that_does_not_parse_has_no_crossings_at_all() {
    assert!(find("const = ;", &file()).is_none());
}

#[test]
fn a_forwarding_function_must_return_the_single_argument_builtin_json_read() {
    let source = "export function read(text: string) { return JSON.parse(text); }
export function widened(text: string) { return JSON.parse(text, reviver); }
export function checked(text: string) { return check(JSON.parse(text)); }
export function* generated(text: string) { return JSON.parse(text); }
export function spread(text: string[]) { return JSON.parse(...text); }
export function optional(text: string) { return JSON.parse?.(text); }
export function empty() { return JSON.parse(); }
function privateRead(text: string) { return JSON.parse(text); }
";
    let spans = super::json_readers(&file(), source).expect("a parsed source");
    let names: Vec<_> = spans
        .iter()
        .map(|span| {
            let start = usize::try_from(span.start).expect("an offset");
            let end = usize::try_from(span.end).expect("an offset");
            &source[start..end]
        })
        .collect();
    assert_eq!(names, ["read"]);

    let shadowed = format!("const JSON = {{parse: (text: string) => text}};\n{source}");
    assert_eq!(super::json_readers(&file(), &shadowed), Some(vec![]));
}
