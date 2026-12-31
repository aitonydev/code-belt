//! Exact native bounds and canonical wire representations, with independent acceptance values.
use ait_core::{self as wire, ContractBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

#[derive(Debug, Deserialize, Serialize, Type)]
#[serde(deny_unknown_fields)]
struct Wide {
    #[serde(
        serialize_with = "ait_core::serialize_decimal",
        deserialize_with = "ait_core::deserialize_decimal"
    )]
    #[specta(type = wire::DecimalU64)]
    count: u64,
    #[serde(
        serialize_with = "ait_core::serialize_decimal",
        deserialize_with = "ait_core::deserialize_decimal"
    )]
    #[specta(type = wire::DecimalI64)]
    minor: i64,
    #[serde(
        serialize_with = "ait_core::serialize_decimal",
        deserialize_with = "ait_core::deserialize_decimal"
    )]
    #[specta(type = wire::DecimalU128)]
    exact: u128,
    #[serde(
        serialize_with = "ait_core::serialize_safe",
        deserialize_with = "ait_core::deserialize_safe"
    )]
    #[specta(type = wire::SafeU64)]
    budget: u64,
    #[serde(
        default,
        serialize_with = "ait_core::serialize_optional_decimal",
        deserialize_with = "ait_core::deserialize_optional_decimal"
    )]
    #[specta(type = Option<wire::DecimalU64>)]
    optional: Option<u64>,
    #[serde(
        serialize_with = "ait_core::serialize_settings",
        deserialize_with = "ait_core::deserialize_settings"
    )]
    #[specta(type = wire::SettingsJson)]
    settings: Value,
    #[serde(
        serialize_with = "ait_core::serialize_json_text",
        deserialize_with = "ait_core::deserialize_json_text"
    )]
    #[specta(type = wire::JsonText)]
    opaque: Value,
}

#[test]
fn explicit_integer_codecs_keep_exact_extremes_and_refuse_rounding_or_noncanonical_text() {
    let valid = json!({"count":"18446744073709551615", "minor":"-9223372036854775808", "exact":"340282366920938463463374607431768211455", "budget":9_007_199_254_740_991_u64, "optional":null, "settings":{"nested":[true,1.5,null]}, "opaque":"{\"wide\":18446744073709551615}"});
    let native: Wide = serde_json::from_value(valid.clone()).unwrap();
    assert_eq!(
        (native.count, native.minor, native.exact),
        (u64::MAX, i64::MIN, u128::MAX)
    );
    assert_eq!(native.opaque["wide"], u64::MAX);
    assert_eq!(serde_json::to_value(&native).unwrap(), valid);
    let mut cases = vec![("exact native extremes", valid.clone(), true)];
    for (field, text) in [
        ("count", "18446744073709551616"),
        ("count", "00"),
        ("count", "+1"),
        ("count", "1\n"),
        ("count", "-0"),
        ("minor", "9223372036854775808"),
        ("minor", "-9223372036854775809"),
        ("minor", "-0"),
        ("exact", "340282366920938463463374607431768211456"),
        ("optional", "18446744073709551616"),
    ] {
        let mut value = valid.clone();
        value[field] = json!(text);
        assert!(
            serde_json::from_value::<Wide>(value.clone()).is_err(),
            "{field}: {text}"
        );
        cases.push((text, value, false));
    }
    for (field, number) in [("count", 1_u64), ("budget", 9_007_199_254_740_992_u64)] {
        let mut value = valid.clone();
        value[field] = json!(number);
        assert!(serde_json::from_value::<Wide>(value.clone()).is_err());
        cases.push((field, value, false));
    }
    let mut excessive = valid;
    excessive["settings"] = json!({"nested":[{"number":9_007_199_254_740_992_u64}]});
    assert!(serde_json::from_value::<Wide>(excessive.clone()).is_err());
    cases.push(("union retains nested numeric policy", excessive, false));
    let contract = ContractBuilder::new("wire", "Wire", "ait-core").value::<Wide>("wide");
    let root = super::workspace_root().unwrap();
    ait_test::check_projections(&root, &contract, CHECKS, &json!(cases)).unwrap();
}

#[test]
fn bounded_numeric_writes_refuse_values_that_would_lose_precision() {
    let value = Wide {
        count: u64::MAX,
        minor: i64::MIN,
        exact: u128::MAX,
        budget: wire::MAX_SAFE_INTEGER + 1,
        optional: None,
        settings: json!(null),
        opaque: json!(null),
    };
    assert!(serde_json::to_value(&value).is_err());
}

const CHECKS: &str = r#"import { WideSchema as InputSchema } from "./input/schemas.ts";
import { WideSchema as OutputSchema } from "./output/schemas.ts";
for (const [name, value, expected] of fixtures) {
    check(name, InputSchema, "input", "Wide", value, expected);
    check(name, OutputSchema, "output", "Wide", value, expected);
}
"#;

#[derive(Clone, Debug, Deserialize, Serialize, Type)]
#[serde(try_from = "i32", into = "i32")]
struct Narrow(i32);

impl Narrow {
    const MINIMUM: i64 = 1;
    const MAXIMUM: i64 = 10;
}
impl TryFrom<i32> for Narrow {
    type Error = &'static str;
    fn try_from(value: i32) -> Result<Self, Self::Error> {
        (Self::MINIMUM..=Self::MAXIMUM)
            .contains(&i64::from(value))
            .then_some(Self(value))
            .ok_or("outside the native interval")
    }
}
impl From<Narrow> for i32 {
    fn from(value: Narrow) -> Self {
        value.0
    }
}

#[test]
fn portable_rule_composition_is_a_conjunction_and_cannot_weaken_an_earlier_bound() {
    use ait_core::{Refinement, Rule};
    for (value, expected) in [(0, false), (1, true), (10, true), (11, false), (100, false)] {
        assert_eq!(Narrow::try_from(value).is_ok(), expected);
    }
    let contract = ContractBuilder::new("rules", "Rules", "ait-core")
        .value::<Narrow>("range")
        .refine::<Narrow>(&[Refinement {
            path: &[],
            rules: &[
                Rule::Number { minimum: Narrow::MINIMUM, maximum: Narrow::MAXIMUM, integer: true },
                Rule::Number { minimum: 0, maximum: 100, integer: false },
                Rule::Finite,
            ],
        }]);
    ait_test::check_projections(
        &super::workspace_root().unwrap(),
        &contract,
        COMPOSITION,
        &json!([]),
    )
    .unwrap();
}

const COMPOSITION: &str = r#"import { NarrowSchema as InputSchema } from "./input/schemas.ts";
import { NarrowSchema as OutputSchema } from "./output/schemas.ts";
for (const [value, expected] of [[0,false],[1,true],[10,true],[11,false],[100,false]] as const) {
    check("conjoined numeric rules input", InputSchema, "input", "Narrow", value, expected);
    check("conjoined numeric rules output", OutputSchema, "output", "Narrow", value, expected);
}
"#;
