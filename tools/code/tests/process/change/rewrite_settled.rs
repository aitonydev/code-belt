//! `change rewrite` with several rules or `settle`, on a TypeScript workspace: nested matches are
//! written over several passes, a rule is scoped by the import of its capture (a namespace import
//! included), rules feed each other, and rules that never settle are refused with nothing written.

use std::path::Path;

use serde_json::{Value, json};

use super::call_with_input;
use crate::asking::text;

const SCHEMAS: &str = "import * as v from \"valibot\";\nexport const names = v.array(v.array(v.string()));\n";
/// Same call shape, but `v` is a local object: it must stay as it is.
const LOOK_ALIKE: &str =
    "const v = { array: (x: unknown) => x, string: () => 1 };\nexport const other = v.array(v.array(v.string()));\n";

fn workspace() -> tempfile::TempDir {
    crate::keys::workspace(
        &[("src/schemas.ts", SCHEMAS), ("src/other.ts", LOOK_ALIKE)],
        false,
    )
}

const ARRAY_OF_STRINGS: &str = "import * as v from \"valibot\";\nexport const a = v.array(v.string());\n";

/// The rule that replaces the valibot import by the one of Effect.
fn import_rule() -> Value {
    json!({
        "pattern": { "language": "typescript", "text": "import * as v from \"valibot\"" },
        "replacement": "import { Schema } from \"effect\"",
    })
}

/// The rules that turn `ARRAY_OF_STRINGS` into Effect schemas, short of its import.
fn array_and_string_rules() -> Vec<Value> {
    vec![
        rule("$V.array($X)", "Schema.Array($X)", "valibot"),
        rule("$V.string()", "Schema.String", "valibot"),
    ]
}

fn rule(text: &str, replacement: &str, module: &str) -> Value {
    let requires = if module.is_empty() {
        json!([])
    } else {
        json!([{ "capture": "V", "module": module }])
    };
    json!({
        "pattern": { "language": "typescript", "text": text, "requires": requires },
        "replacement": replacement,
    })
}

/// One settled rewrite of the workspace, as a request on standard input.
fn settled(root: &Path, state: &Path, request: &Value) -> (Option<i32>, Value) {
    let input = serde_json::to_vec(request).expect("a request");
    let arguments = ["change", "rewrite", "--request", "-", "--json"];
    let output = call_with_input(root, state, &arguments, Some(&input), &[]);
    let answer = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    (output.status.code(), answer)
}

/// The edits of the plan that the rules make of the workspace, after the exit status 0 that a
/// complete plan has.
fn planned_edits(root: &Path, rules: &[Value]) -> Vec<Value> {
    let state = tempfile::tempdir().expect("a state folder");
    let (code, planned) = settled(root, state.path(), &request(rules));
    assert_eq!(code, Some(0), "{planned}");
    crate::asking::list(&planned["value"]["plan"]["edits"]).to_vec()
}

fn request(rules: &[Value]) -> Value {
    let mut first = rules[0].clone();
    first["rules"] = Value::Array(rules[1..].to_vec());
    first
}

/// The text of one line of `source` after the single-line edit `edit`, counting columns in bytes
/// (the sources here are ASCII).
fn line_after(source: &str, edit: &Value) -> String {
    let line = usize::try_from(edit["span"]["start"]["line"].as_u64().expect("a line")).expect("a line number");
    let column = |at: &str| usize::try_from(edit["span"][at]["column"].as_u64().expect("a column")).expect("a column") - 1;
    let mut text = source.lines().nth(line - 1).expect("the line").to_owned();
    text.replace_range(column("start")..column("end"), text_of(&edit["newText"]));
    text
}

fn text_of(value: &Value) -> &str {
    text(value)
}

#[test]
fn nested_matches_are_written_on_later_passes_and_only_where_the_namespace_resolves() {
    let root = workspace();
    let state = tempfile::tempdir().expect("a state folder");
    let mut rules = array_and_string_rules();
    rules.push(rule("$V.number()", "Schema.Number", "valibot"));
    rules.push(rule("Schema.Array($X)", "Schema.Array($X)", ""));
    let (code, planned) = settled(root.path(), state.path(), &request(&rules));
    assert_eq!(code, Some(0), "{planned}");
    assert_eq!(planned["value"]["effected"], "planned", "{planned}");
    assert_eq!(
        planned["value"]["plan"]["rewriteCounts"],
        json!([
            {"rule": 0, "replacements": 2, "files": ["src/schemas.ts"]},
            {"rule": 1, "replacements": 1, "files": ["src/schemas.ts"]},
            {"rule": 2, "replacements": 0, "files": []},
            {"rule": 3, "replacements": 0, "files": []}
        ])
    );
    let planned_edits = crate::asking::list(&planned["value"]["plan"]["edits"]);
    assert_eq!(planned_edits.len(), 1, "{planned}");
    assert_eq!(text(&planned_edits[0]["span"]["file"]), "src/schemas.ts");
    assert_eq!(
        line_after(SCHEMAS, &planned_edits[0]),
        "export const names = Schema.Array(Schema.Array(Schema.String));"
    );
    let on_disk = std::fs::read_to_string(root.path().join("src/schemas.ts")).expect("a file");
    assert_eq!(on_disk, SCHEMAS, "a plan writes nothing");
}

#[test]
fn a_rule_feeds_the_next_and_the_end_is_one_edit_per_file() {
    let root = workspace();
    let rules = [
        rule("$V.string()", "Schema.String", "valibot"),
        rule("Schema.String", "Schema.NonEmptyString", ""),
    ];
    let edits = planned_edits(root.path(), &rules);
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(
        line_after(SCHEMAS, &edits[0]),
        "export const names = v.array(v.array(Schema.NonEmptyString));"
    );
}

#[test]
fn rules_that_never_settle_are_refused_and_name_the_pattern() {
    let root = workspace();
    let state = tempfile::tempdir().expect("a state folder");
    let mut growing = rule("$V.string()", "$V.string() + 0", "valibot");
    growing["settle"] = json!(true);
    let (code, refused) = settled(root.path(), state.path(), &growing);
    assert_eq!(code, Some(3), "{refused}");
    assert_eq!(refused["kind"], "refused", "{refused}");
    assert_eq!(
        text(&refused["refusal"]["why"]["kind"]),
        "rewrite_not_settled",
        "{refused}"
    );
    assert!(
        text(&refused["refusal"]["why"]["pattern"]).contains("$V.string()"),
        "{refused}"
    );
}

#[test]
fn a_selector_reaches_a_type_position_that_is_no_statement_alone() {
    let source = "import * as v from \"valibot\";\nexport const S = v.string();\nexport type A = v.InferOutput<typeof S>;\n";
    let root = crate::keys::workspace(&[("src/types.ts", source)], false);
    let state = tempfile::tempdir().expect("a state folder");
    let mut rewriting = rule(
        "type T = $V.InferOutput<$X>",
        "Schema.Schema.Type<$X>",
        "valibot",
    );
    rewriting["pattern"]["selector"] = json!("generic_type");
    rewriting["settle"] = json!(true);
    let (code, planned) = settled(root.path(), state.path(), &rewriting);
    assert_eq!(code, Some(0), "{planned}");
    let planned_edits = crate::asking::list(&planned["value"]["plan"]["edits"]);
    assert_eq!(planned_edits.len(), 1, "{planned}");
    assert_eq!(
        line_after(source, &planned_edits[0]),
        "export type A = Schema.Schema.Type<typeof S>;"
    );
}

#[test]
fn a_rule_runs_only_when_the_rules_before_it_are_settled_so_the_import_rule_goes_last() {
    let root = crate::keys::workspace(&[("src/a.ts", ARRAY_OF_STRINGS)], false);
    let import = import_rule();
    let mut rules = array_and_string_rules();
    rules.push(import);
    let edits = planned_edits(root.path(), &rules);
    assert_eq!(edits.len(), 1, "one edit holds the whole file: {edits:?}");
    let edit = &edits[0];
    assert_eq!(edit["span"]["start"]["line"], 1, "{edit}");
    assert_eq!(edit["span"]["end"]["line"], 2, "{edit}");
    assert_eq!(
        text(&edit["newText"]),
        "{ Schema } from \"effect\"\nexport const a = Schema.Array(Schema.String",
        "the import was still there when the other rules ran: {edit}"
    );
}

#[test]
fn a_rule_with_unless_is_held_back_in_a_file_where_a_use_is_left() {
    let fully = "import * as v from \"valibot\";\nexport const a = v.string();\n";
    let leftover = "import * as v from \"valibot\";\nexport const b = v.pipe(v.string(), v.minLength(1));\n";
    let root = crate::keys::workspace(&[("src/a.ts", fully), ("src/b.ts", leftover)], false);
    let mut import = import_rule();
    import["unless"] = json!([{
        "language": "typescript",
        "text": "$V.$P",
        "requires": [{ "capture": "V", "module": "valibot" }],
    }]);
    let rules = [rule("$V.string()", "Schema.String", "valibot"), import];
    let state = tempfile::tempdir().expect("a state folder");
    let (code, planned) = settled(root.path(), state.path(), &request(&rules));
    assert_eq!(code, Some(0), "{planned}");
    let edits = crate::asking::list(&planned["value"]["plan"]["edits"]);
    let by_file: Vec<String> = edits
        .iter()
        .map(|e| text(&e["span"]["file"]).to_owned())
        .collect();
    assert_eq!(by_file, ["src/a.ts", "src/b.ts"], "{planned}");
    assert_eq!(
        planned["value"]["plan"]["rewriteCounts"],
        json!([
            {"rule": 0, "replacements": 2, "files": ["src/a.ts", "src/b.ts"]},
            {"rule": 1, "replacements": 1, "files": ["src/a.ts"]}
        ])
    );
    assert!(
        text(&edits[0]["newText"]).starts_with("{ Schema } from"),
        "the file with no use left lost its import: {planned}"
    );
    assert!(
        !text(&edits[1]["newText"]).contains("effect"),
        "the file with v.pipe left kept its import: {planned}"
    );
}

#[test]
fn a_gap_that_text_since_rewritten_no_longer_has_is_not_reported() {
    let root = crate::keys::workspace(&[("src/a.ts", ARRAY_OF_STRINGS)], false);
    let import = import_rule();
    // Before the import rule runs, the rewritten `Schema.Array(...)` matches this one with a
    // `Schema` that the file does not yet import: a gap in text that the last rule then changes.
    let mut rules = array_and_string_rules();
    rules.extend([rule("$V.Array($X)", "$V.Array($X)", "valibot"), import]);
    let state = tempfile::tempdir().expect("a state folder");
    let (code, planned) = settled(root.path(), state.path(), &request(&rules));
    assert_eq!(code, Some(0), "a stale gap was reported: {planned}");
}

#[test]
fn an_unchanged_outer_match_does_not_hide_effective_inner_replacements() {
    let source = "export const result = f(f(a, b), f(a, b));\n";
    let root = crate::keys::workspace(&[("src/a.ts", source)], false);
    let state = tempfile::tempdir().expect("a state folder");
    let mut rewriting = rule("f($A, $B)", "f($A, $A)", "");
    rewriting["settle"] = json!(true);
    let (status, planned) = settled(root.path(), state.path(), &rewriting);
    assert_eq!(status, Some(0), "{planned}");
    assert_eq!(
        planned["value"]["plan"]["rewriteCounts"],
        json!([
            {"rule": 0, "replacements": 2, "files": ["src/a.ts"]}
        ])
    );
    let edits = crate::asking::list(&planned["value"]["plan"]["edits"]);
    assert_eq!(edits.len(), 1, "{planned}");
    assert_eq!(
        line_after(source, &edits[0]),
        "export const result = f(f(a, a), f(a, a));"
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join("src/a.ts")).expect("unchanged source"),
        source
    );
}

#[test]
fn an_unchanged_outer_match_cannot_conceal_an_inner_cycle() {
    let source = "export const result = (a + b) + (a + b);\n";
    let root = crate::keys::workspace(&[("src/a.ts", source)], false);
    let state = tempfile::tempdir().expect("a state folder");
    let mut rewriting = rule("$A + $B", "$B + $A", "");
    rewriting["settle"] = json!(true);
    let (status, refused) = settled(root.path(), state.path(), &rewriting);
    assert_eq!(status, Some(3), "{refused}");
    assert_eq!(
        refused["refusal"]["why"]["kind"], "rewrite_not_settled",
        "{refused}"
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join("src/a.ts")).expect("unchanged source"),
        source
    );
}
