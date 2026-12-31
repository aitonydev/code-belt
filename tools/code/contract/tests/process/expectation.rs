//! Optional list expectations have one admission rule across native and portable requests.

use serde_json::json;

#[test]
fn list_expectations_admit_none_omission_and_null_but_no_other_value() {
    let plain = json!({"kind":"name","name":["missing"]});
    let explicit = json!({"kind":"name","name":["missing"],"expect":"none"});
    let with_null = json!({"kind":"name","name":["missing"],"expect":null});
    let invalid = json!({"kind":"name","name":["missing"],"expect":"some"});
    let a: code_contract::Find = serde_json::from_value(plain.clone()).unwrap();
    assert_eq!(
        serde_json::from_value::<code_contract::Find>(with_null.clone()).unwrap(),
        a
    );
    assert_eq!(serde_json::to_value(a).unwrap(), plain);
    let b: code_contract::Find = serde_json::from_value(explicit.clone()).unwrap();
    assert_eq!(serde_json::to_value(b).unwrap(), explicit);
    assert!(serde_json::from_value::<code_contract::Find>(invalid.clone()).is_err());
    super::projections(
        CHECKS,
        &json!({"plain":plain,"explicit":explicit,"null":with_null,"invalid":invalid}),
    )
    .unwrap();
}

const CHECKS: &str = r#"import { FindSchema } from "./input/schemas.ts";
check("omitted expectation", FindSchema, "input", "Find", fixtures.plain, true);
check("explicit none", FindSchema, "input", "Find", fixtures.explicit, true);
check("null expectation", FindSchema, "input", "Find", fixtures.null, true);
check("unknown expectation", FindSchema, "input", "Find", fixtures.invalid, false);
"#;
