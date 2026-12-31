//! All wire projections require the separate unused-file facts.

use serde_json::json;

#[test]
fn unused_file_facts_are_required_and_preserve_their_origin() {
    let value = json!({
        "unused":[], "unusedFiles":[{"file":"src/orphan.ts","origin":{
            "source":"module_graph","program":{"name":"code-belt","version":"0.0.0"}
        }}], "frameworkUses":[], "limits":[], "snapshot":"example", "providers":[]
    });
    let answered = json!({"kind":"answered","value":value,"coverage":{"population":1}});
    let mut missing = answered.clone();
    missing["value"]
        .as_object_mut()
        .unwrap()
        .remove("unusedFiles");
    let mut with_null = answered.clone();
    with_null["value"]["unusedFiles"] = serde_json::Value::Null;
    let decoded: code_contract::UnusedOutcome = serde_json::from_value(answered.clone()).unwrap();
    assert_eq!(serde_json::to_value(decoded).unwrap(), answered);
    assert!(serde_json::from_value::<code_contract::UnusedOutcome>(missing.clone()).is_err());
    assert!(serde_json::from_value::<code_contract::UnusedOutcome>(with_null.clone()).is_err());
    super::projections(
        CHECKS,
        &json!({"answered":answered,"missing":missing,"null":with_null}),
    )
    .unwrap();
}

const CHECKS: &str = r#"import { UnusedOutcomeSchema } from "./output/schemas.ts";
check("unused file origin", UnusedOutcomeSchema, "output", "UnusedOutcome", fixtures.answered, true);
check("missing unused files", UnusedOutcomeSchema, "output", "UnusedOutcome", fixtures.missing, false);
check("null unused files", UnusedOutcomeSchema, "output", "UnusedOutcome", fixtures.null, false);
"#;
