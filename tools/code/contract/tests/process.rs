//! The native Code Belt declarations feed both portable validators; no adapted DTO oracle.
use serde_json::{Value, json};
use std::path::PathBuf;

#[path = "process/expectation.rs"]
mod expectation;

fn projections(checks: &str, fixtures: &Value) -> Result<(), String> {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").ok_or("Cargo names the crate folder")?);
    ait_test::check_projections(
        &root,
        &code_contract::generated::builder(),
        checks,
        fixtures,
    )
}
#[path = "process/unused.rs"]
mod unused;

#[test]
fn portable_projections_keep_the_native_symbol_line_and_gap_refusals() {
    let request = json!({"target":{"kind":"symbol","file":"a.ts","name":["Name"],"line":1}});
    let mut empty_name = request.clone();
    empty_name["target"]["name"] = json!([]);
    let mut zero_line = request.clone();
    zero_line["target"]["line"] = json!(0);
    assert!(serde_json::from_value::<code_contract::Refs>(request.clone()).is_ok());
    assert!(serde_json::from_value::<code_contract::Refs>(empty_name.clone()).is_err());
    assert!(serde_json::from_value::<code_contract::Refs>(zero_line.clone()).is_err());
    let value: Value = serde_json::from_str(include_str!("../../tests/fixtures/answer-wire.json")).unwrap();
    let incomplete = json!({"kind":"incomplete","value":value,"coverage":{"population":1,"gaps":[{"kind":"unreadable_file","file":"a.ts","reason":"denied"}]}});
    let mut empty_gaps = incomplete.clone();
    empty_gaps["coverage"]["gaps"] = json!([]);
    assert!(serde_json::from_value::<code_contract::RefsSymbolOutcome>(incomplete.clone()).is_ok());
    assert!(serde_json::from_value::<code_contract::RefsSymbolOutcome>(empty_gaps.clone()).is_err());
    let range = json!({"kind":"range","base":"main~2","head":"HEAD"});
    let option_as_revision = json!({"kind":"range","base":"--all","head":"HEAD"});
    let control_in_revision = json!({"kind":"range","base":"main","head":"HEAD\n"});
    let fixture = json!({
        "request":request,"emptyName":empty_name,"zeroLine":zero_line,
        "incomplete":incomplete,"emptyGaps":empty_gaps,"range":range,
        "optionAsRevision":option_as_revision,"controlInRevision":control_in_revision
    });
    let crate_folder = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = crate_folder.ancestors().nth(3).unwrap();
    ait_test::check_projections(root, &code_contract::generated::builder(), CHECKS, &fixture).unwrap();
}

const CHECKS: &str = r#"import { ChangeSetSchema, RefsSchema } from "./input/schemas.ts";
import { RefsOutcomeSchema } from "./output/schemas.ts";
check("valid request", RefsSchema, "input", "Refs", fixtures.request, true);
check("empty symbol", RefsSchema, "input", "Refs", fixtures.emptyName, false);
check("zero line", RefsSchema, "input", "Refs", fixtures.zeroLine, false);
check("valid incomplete", RefsOutcomeSchema, "output", "RefsOutcome", fixtures.incomplete, true);
check("empty Code Belt gaps", RefsOutcomeSchema, "output", "RefsOutcome", fixtures.emptyGaps, false);
check("valid change range", ChangeSetSchema, "input", "ChangeSet", fixtures.range, true);
check("option as revision", ChangeSetSchema, "input", "ChangeSet", fixtures.optionAsRevision, false);
check("control character in revision", ChangeSetSchema, "input", "ChangeSet", fixtures.controlInRevision, false);
"#;

fn invalid_evidence() -> [Value; 5] {
    [
        json!({"name":"","version":"1.2.3"}),
        json!({"name":"tsrs","version":""}),
        json!({"kind":"stale","snapshot":"","changed":["a.ts"]}),
        json!({"kind":"stale","snapshot":"abc","changed":[]}),
        json!({"kind":"span","file":"a.ts","first":3,"last":2}),
    ]
}

#[test]
fn native_evidence_values_refuse_invalid_wire_data() {
    use code_contract::{Freshness, Provider, Selector};
    use serde::Deserialize as _;
    let [name, version, snapshot, changed, span] = invalid_evidence();
    assert_eq!(
        [
            serde_json::from_value::<Provider>(name).is_err(),
            serde_json::from_value::<Provider>(version).is_err(),
            serde_json::from_value::<Freshness>(snapshot).is_err(),
            serde_json::from_value::<Freshness>(changed).is_err(),
            serde_json::from_value::<Selector>(span.clone()).is_err(),
            Selector::deserialize(span).is_err(),
        ],
        [true; 6]
    );
}

#[test]
fn effect_schema_refuses_invalid_evidence_values() {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    ait_test::check_projections(
        &root,
        &code_contract::generated::builder(),
        EVIDENCE_CHECKS,
        &json!(invalid_evidence()),
    )
    .unwrap();
}

const EVIDENCE_CHECKS: &str = r#"import { SelectorSchema } from "./input/schemas.ts";
import { FreshnessSchema, ProviderSchema } from "./output/schemas.ts";
const cases = [
  ["empty provider name", accepts(ProviderSchema, fixtures[0])],
  ["empty provider version", accepts(ProviderSchema, fixtures[1])],
  ["empty stale snapshot", accepts(FreshnessSchema, fixtures[2])],
  ["empty changed files", accepts(FreshnessSchema, fixtures[3])],
  ["reversed line span", accepts(SelectorSchema, fixtures[4])],
];
const accepted = cases.filter(([, success]) => success).map(([name]) => name);
if (accepted.length > 0) throw new Error(`accepted invalid values: ${accepted.join(", ")}`);
check("empty provider name", ProviderSchema, "output", "Provider", fixtures[0], false);
check("empty provider version", ProviderSchema, "output", "Provider", fixtures[1], false);
check("empty stale snapshot", FreshnessSchema, "output", "Freshness", fixtures[2], false);
check("empty changed files", FreshnessSchema, "output", "Freshness", fixtures[3], false);
check("stale evidence", FreshnessSchema, "output", "Freshness", {...fixtures[2], snapshot: "abc"}, true);
check("single-line span", SelectorSchema, "input", "Selector", {...fixtures[4], last: 3}, true);
"#;

/// An answered file reply with one reference from `docs/entry.md` to `reference`.
fn format_reply(target: &Value, reference: &Value) -> Value {
    let from = json!({"file":"docs/entry.md","start":{"line":1,"column":1},"end":{"line":1,"column":5}});
    let origin = json!({"source":"syntax","program":{"name":"tree-sitter-md","version":"0.5.3"}});
    json!({
        "kind":"answered",
        "coverage":{"population":1},
        "value":{
            "target":target,"moduleEdges":[],"limits":[],"snapshot":"example",
            "formatReferences":[{"from":from,"to":reference,"origin":origin}]
        }
    })
}

#[test]
fn the_wire_accepts_format_references_without_symbol_declarations() {
    let file = json!({"kind":"file","file":"docs/entry.md"});
    let anchor = json!({"kind":"anchor","file":"docs/guide.md","anchor":"sessions"});
    let property = json!({"kind":"css_custom_property","file":"styles/theme.css","name":"--ink"});
    let table = json!({"kind":"sql_table","file":"sql/schema.sql","name":"public.messages"});
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let blank = json!({"kind":"anchor","file":"docs/guide.md","anchor":""});
    let fixtures = json!({
        "incoming":format_reply(&anchor, &anchor),"file":format_reply(&file, &file),
        "property":format_reply(&file, &property),"table":format_reply(&file, &table),
        "blank":format_reply(&file, &blank)
    });
    assert!(serde_json::from_value::<code_contract::FileAnswer>(fixtures["blank"]["value"].clone()).is_err());
    ait_test::check_projections(
        &root,
        &code_contract::generated::builder(),
        FORMAT_CHECKS,
        &fixtures,
    )
    .unwrap();
}

const FORMAT_CHECKS: &str = r#"import { RefsOutcomeSchema, UsesOutcomeSchema } from "./output/schemas.ts";
check("incoming anchor reference", RefsOutcomeSchema, "output", "RefsOutcome", fixtures.incoming, true);
check("outgoing file reference", UsesOutcomeSchema, "output", "UsesOutcome", fixtures.file, true);
check("custom property target", UsesOutcomeSchema, "output", "UsesOutcome", fixtures.property, true);
check("SQL table target", UsesOutcomeSchema, "output", "UsesOutcome", fixtures.table, true);
check("empty anchor name", UsesOutcomeSchema, "output", "UsesOutcome", fixtures.blank, false);
"#;

#[test]
fn module_edges_require_ordered_positions_and_reach_starts_at_depth_one() {
    use code_contract::{ModuleEdge, Reached, Span};
    let start = json!({"line":1,"column":4});
    let end = json!({"line":2,"column":1});
    let span = json!({"file":"a.ts","start":start,"end":end});
    let reversed = json!({"file":"a.ts","start":end,"end":start});
    let edge = json!({
        "from":span,"to":"b.ts","kind":"re_export",
        "origin":{"source":"module_graph","program":{"name":"oxc_resolver","version":"11.25.0"}}
    });
    let mut bad_edge = edge.clone();
    bad_edge["from"] = reversed.clone();
    let reached = json!({"via":edge,"depth":1});
    let place = json!({"via":{"at":span},"depth":1});
    let zero = json!({"via":edge,"depth":0});
    assert!(serde_json::from_value::<Span>(reversed.clone()).is_err());
    assert!(serde_json::from_value::<ModuleEdge>(bad_edge.clone()).is_err());
    assert!(serde_json::from_value::<Reached>(zero.clone()).is_err());
    assert!(serde_json::from_value::<Reached>(reached.clone()).is_ok());
    assert!(serde_json::from_value::<Reached>(place.clone()).is_ok());
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    ait_test::check_projections(
        &root,
        &code_contract::generated::builder(),
        REACH_CHECKS,
        &json!({"span":span,"reversed":reversed,"edge":edge,"badEdge":bad_edge,"reached":reached,"place":place,"zero":zero}),
    )
    .unwrap();
}

const REACH_CHECKS: &str = r#"import { ModuleEdgeSchema, ReachedSchema, SpanSchema } from "./output/schemas.ts";
check("ordered cross-line span", SpanSchema, "output", "Span", fixtures.span, true);
check("module edge", ModuleEdgeSchema, "output", "ModuleEdge", fixtures.edge, true);
check("reached file", ReachedSchema, "output", "Reached", fixtures.reached, true);
check("reached place", ReachedSchema, "output", "Reached", fixtures.place, true);
check("depth starts at one", ReachedSchema, "output", "Reached", fixtures.zero, false);
if (accepts(SpanSchema, fixtures.reversed)) throw new Error("accepted a reversed span");
if (accepts(ModuleEdgeSchema, fixtures.badEdge)) throw new Error("accepted an edge with a reversed span");
"#;

#[test]
fn a_sql_dialect_gap_preserves_absence_and_an_unsupported_name() {
    use code_contract::Gap;

    let gap = |dialect: Value| {
        json!({
            "kind":"unknown_sql_dialect","file":"sql/schema.sql","dialect":dialect
        })
    };
    let missing = gap(Value::Null);
    let unsupported = gap(json!("fictional"));
    let blank = gap(json!(""));
    for (fixture, expected) in [
        (&missing, "sql/schema.sql has no SQL dialect declaration"),
        (
            &unsupported,
            "sql/schema.sql declares the unsupported SQL dialect \"fictional\"",
        ),
    ] {
        let decoded = serde_json::from_value::<Gap>(fixture.clone()).unwrap();
        assert_eq!(
            decoded.location().map(code_contract::WorkspacePath::as_str),
            Some("sql/schema.sql")
        );
        assert_eq!(decoded.to_string(), expected);
        assert_eq!(serde_json::to_value(decoded).unwrap(), *fixture);
    }
    assert!(serde_json::from_value::<Gap>(blank.clone()).is_err());
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    ait_test::check_projections(
        &root,
        &code_contract::generated::builder(),
        SQL_DIALECT_CHECKS,
        &json!({"missing":missing,"unsupported":unsupported,"blank":blank}),
    )
    .unwrap();
}

const SQL_DIALECT_CHECKS: &str = r#"import { GapSchema } from "./output/schemas.ts";
check("missing SQL dialect", GapSchema, "output", "Gap", fixtures.missing, true);
check("unsupported SQL dialect", GapSchema, "output", "Gap", fixtures.unsupported, true);
check("empty SQL dialect", GapSchema, "output", "Gap", fixtures.blank, false);
"#;

#[test]
fn a_file_reply_is_a_refs_and_a_uses_outcome() {
    let file = json!({"kind":"file","file":"docs/entry.md"});
    let reply = format_reply(&file, &file);
    assert!(serde_json::from_value::<code_contract::RefsOutcome>(reply.clone()).is_ok());
    assert!(serde_json::from_value::<code_contract::UsesOutcome>(reply).is_ok());
}
