//! Explicit codecs for values whose native integer range is wider than a JSON number.
//!
//! Owners opt in on each field with Serde and Specta attributes. No exporter setting converts
//! arbitrary wide integers to numbers. Decimal text is canonical (no plus, leading zero or -0).
use serde::Serialize;
use specta::Type;

use crate::{Refinement, Rule};

/// Both numeric codec families validate the same serialized JSON instance before handing it
/// to Serde. Their predicates differ; the read/write mechanics do not.
fn serialize_checked<T: Serialize, S: serde::Serializer>(
    value: &T,
    serializer: S,
    check: fn(&serde_json::Value) -> Result<(), &'static str>,
) -> Result<S::Ok, S::Error> {
    let value = serde_json::to_value(value).map_err(serde::ser::Error::custom)?;
    check(&value).map_err(serde::ser::Error::custom)?;
    value.serialize(serializer)
}

fn deserialize_checked<'de, T: serde::de::DeserializeOwned, D: serde::Deserializer<'de>>(
    deserializer: D,
    check: fn(&serde_json::Value) -> Result<(), &'static str>,
) -> Result<T, D::Error> {
    use serde::{Deserialize as _, de::Error as _};
    let value = serde_json::Value::deserialize(deserializer)?;
    check(&value).map_err(D::Error::custom)?;
    serde_json::from_value(value).map_err(D::Error::custom)
}

// Serde's with-module API needs these two entry points for each checked codec. Only the
// admission predicate varies; keep the bridge signatures and mechanics in one declaration.
macro_rules! checked_codec {
    () => {
        pub fn serialize<T: serde::Serialize, S: serde::Serializer>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
            super::serialize_checked(value, serializer, bounded)
        }
        pub fn deserialize<'de, T: serde::de::DeserializeOwned, D: serde::Deserializer<'de>>(
            deserializer: D,
        ) -> Result<T, D::Error> {
            super::deserialize_checked(deserializer, bounded)
        }
    };
}

/// The largest integer exactly represented by every JavaScript number.
const MAX_SAFE_BOUND: i64 = 9_007_199_254_740_991;
pub const MAX_SAFE_INTEGER: u64 = MAX_SAFE_BOUND.unsigned_abs();
const SIZE_MAXIMUM: &str = if usize::BITS == 64 {
    "18446744073709551615"
} else {
    "4294967295"
};

/// Reflection of an explicitly decimal-encoded unsigned count.
#[derive(Debug, Type)]
#[specta(type = String)]
pub struct DecimalU64;

/// Reflection of an explicitly decimal-encoded signed amount.
#[derive(Debug, Type)]
#[specta(type = String)]
pub struct DecimalI64;

/// Reflection of an explicitly decimal-encoded exact cost.
#[derive(Debug, Type)]
#[specta(type = String)]
pub struct DecimalU128;

/// Reflection of an explicitly decimal-encoded native collection count.
#[derive(Debug, Type)]
#[specta(type = String)]
pub struct DecimalSize;

/// Reflection of a resource measurement admitted only within the exact JSON integer range.
#[derive(Debug, Type)]
#[specta(type = FiniteNumber)]
pub struct SafeU64;

/// Reflection of a positive resource budget admitted within the exact JSON integer range.
#[derive(Debug, Type)]
#[specta(type = FiniteNumber)]
pub struct PositiveSafeU64;

/// A finite numeric wire shape. Unlike a raw Rust float, this codec cannot serialize NaN or
/// infinity as null. The public finite-number marker preserves that distinction in TypeScript.
#[derive(Debug, Type)]
#[specta(type = FiniteShape)]
pub struct FiniteNumber;

struct FiniteShape;
impl Type for FiniteShape {
    fn definition(_: &mut specta::Types) -> specta::datatype::DataType {
        use specta::datatype::{DataType, Enum, Field, Primitive, Variant};
        let mut shape = Enum::default();
        shape
            .attributes
            .insert(specta::markers::SERDE_CONTAINER_UNTAGGED, true);
        shape
            .attributes
            .insert(specta::markers::FINITE_NUMBER_MARKER, true);
        shape.variants.push((
            "number".into(),
            Variant::unnamed()
                .field(Field::new(DataType::Primitive(Primitive::f64)))
                .build(),
        ));
        DataType::Enum(shape)
    }
}

/// Reflection of Serde's positive 32-bit position or size.
#[derive(Debug, Type)]
#[specta(type = u32)]
pub struct PositiveU32;

/// Reflection of Serde's positive byte, used for nonzero process exit codes.
#[derive(Debug, Type)]
#[specta(type = u8)]
pub struct PositiveU8;

/// Opaque JSON carried as text so an embedded wide integer reaches Rust without rounding.
#[derive(Debug, Type)]
#[specta(type = String)]
pub struct JsonText;

/// Exact JSON tool settings: numbers are finite and bounded; integer values are safe in JS.
#[derive(Debug, serde::Deserialize, Serialize, Type)]
#[serde(untagged)]
pub enum SettingsJson {
    Null(()),
    Boolean(bool),
    Number(SettingsNumber),
    String(String),
    Array(#[specta(type = Vec<SettingsJson>)] Vec<Self>),
    Object(#[specta(type = std::collections::BTreeMap<String, SettingsJson>)] std::collections::BTreeMap<String, Self>),
}

#[derive(Debug, Serialize, Type)]
#[serde(transparent)]
pub struct SettingsNumber(#[specta(type = FiniteNumber)] serde_json::Number);

impl<'de> serde::Deserialize<'de> for SettingsNumber {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let number = serde_json::Number::deserialize(deserializer)?;
        let exact_limit = serde_json::Number::from(MAX_SAFE_BOUND).as_f64();
        if number
            .as_f64()
            .zip(exact_limit)
            .is_some_and(|(n, limit)| n.abs() <= limit)
        {
            Ok(Self(number))
        } else {
            Err(D::Error::custom(
                "JSON tool setting number exceeds the exact wire range",
            ))
        }
    }
}

/// Serde codec for an opaque JSON value or object, carried as JSON text on the public wire.
pub(crate) mod json_text {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

    pub fn serialize<T: Serialize, S: Serializer>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
        let text = serde_json::to_string(value).map_err(serde::ser::Error::custom)?;
        serializer.serialize_str(&text)
    }

    pub fn deserialize<'de, T: serde::de::DeserializeOwned, D: Deserializer<'de>>(deserializer: D) -> Result<T, D::Error> {
        serde_json::from_str(&String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

/// Serde codec of gate tool settings, checked recursively at this explicit field boundary.
pub(crate) mod settings {
    checked_codec!();

    fn bounded(value: &serde_json::Value) -> Result<(), &'static str> {
        // The codec's actual Serde type owns its recursive shape and bounded number reader.
        serde_json::from_value::<super::SettingsJson>(value.clone())
            .map(|_| ())
            .map_err(|_| "JSON tool setting number exceeds the exact wire range")
    }
}

/// Serde's field codec for an exact decimal integer of the field's native type.
pub(crate) mod decimal {
    use serde::{Deserialize, Deserializer, Serializer, de::Error as _};
    use std::{fmt::Display, str::FromStr};

    pub fn serialize<T: Display, S: Serializer>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub fn deserialize<'de, T, D>(deserializer: D) -> Result<T, D::Error>
    where
        T: FromStr + Display,
        T::Err: Display,
        D: Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        let value: T = text.parse().map_err(D::Error::custom)?;
        if value.to_string() != text {
            return Err(D::Error::custom("expected a canonical decimal integer"));
        }
        Ok(value)
    }
}

/// The same exact decimal codec through an optional field.
pub(crate) mod optional_decimal {
    use super::decimal;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::{fmt::Display, str::FromStr};

    #[derive(Deserialize, Serialize)]
    #[serde(transparent)]
    struct Decimal<T>(#[serde(with = "decimal")] T)
    where
        T: FromStr + Display,
        T::Err: Display;

    pub fn serialize<T, S>(value: &Option<T>, serializer: S) -> Result<S::Ok, S::Error>
    where
        T: FromStr + Display,
        T::Err: Display,
        S: Serializer,
    {
        value
            .as_ref()
            .map(ToString::to_string)
            .serialize(serializer)
    }

    pub fn deserialize<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
    where
        T: FromStr + Display,
        T::Err: Display,
        D: Deserializer<'de>,
    {
        Option::<Decimal<T>>::deserialize(deserializer).map(|value| value.map(|v| v.0))
    }
}

/// A numeric codec for bounded resource counts and budgets; validates on write as well as read.
pub(crate) mod safe {
    use super::MAX_SAFE_INTEGER;
    checked_codec!();

    fn bounded(value: &serde_json::Value) -> Result<(), &'static str> {
        let valid = match value {
            serde_json::Value::Null => true,
            serde_json::Value::Object(fields) => fields.values().all(|v| bounded(v).is_ok()),
            number => number.as_u64().is_some_and(|n| n <= MAX_SAFE_INTEGER),
        };
        if valid {
            return Ok(());
        }
        Err("expected an unsigned integer no greater than 9007199254740991")
    }
}

impl FiniteNumber {
    const REFINEMENTS: &'static [Refinement] = &[Refinement { path: &[], rules: &[Rule::Finite] }];
}

impl SettingsNumber {
    const REFINEMENTS: &'static [Refinement] = &[Refinement {
        path: &[],
        rules: &[Rule::Number { minimum: -MAX_SAFE_BOUND, maximum: MAX_SAFE_BOUND, integer: false }],
    }];
}

impl PositiveU32 {
    const REFINEMENTS: &'static [Refinement] =
        &[Refinement { path: &[], rules: &[Rule::Number { minimum: 1, maximum: 4_294_967_295, integer: true }] }];
}

impl PositiveU8 {
    const REFINEMENTS: &'static [Refinement] =
        &[Refinement { path: &[], rules: &[Rule::Number { minimum: 1, maximum: 255, integer: true }] }];
}

impl DecimalU64 {
    const REFINEMENTS: &'static [Refinement] =
        &[Refinement { path: &[], rules: &[Rule::Decimal { maximum: "18446744073709551615", negative: "0" }] }];
}

impl DecimalI64 {
    const REFINEMENTS: &'static [Refinement] = &[Refinement {
        path: &[],
        rules: &[Rule::Decimal { maximum: "9223372036854775807", negative: "9223372036854775808" }],
    }];
}

impl DecimalU128 {
    const REFINEMENTS: &'static [Refinement] = &[Refinement {
        path: &[],
        rules: &[Rule::Decimal { maximum: "340282366920938463463374607431768211455", negative: "0" }],
    }];
}

impl DecimalSize {
    const REFINEMENTS: &'static [Refinement] =
        &[Refinement { path: &[], rules: &[Rule::Decimal { maximum: SIZE_MAXIMUM, negative: "0" }] }];
}

impl SafeU64 {
    const REFINEMENTS: &'static [Refinement] =
        &[Refinement { path: &[], rules: &[Rule::Number { minimum: 0, maximum: MAX_SAFE_BOUND, integer: true }] }];
}

impl PositiveSafeU64 {
    const REFINEMENTS: &'static [Refinement] =
        &[Refinement { path: &[], rules: &[Rule::Number { minimum: 1, maximum: MAX_SAFE_BOUND, integer: true }] }];
}

pub(crate) fn policies(contract: crate::ContractBuilder) -> crate::ContractBuilder {
    contract
        .refine_if_present::<FiniteNumber>(FiniteNumber::REFINEMENTS)
        .refine_if_present::<SettingsNumber>(SettingsNumber::REFINEMENTS)
        .refine_if_present::<PositiveU32>(PositiveU32::REFINEMENTS)
        .refine_if_present::<PositiveU8>(PositiveU8::REFINEMENTS)
        .refine_if_present::<DecimalU64>(DecimalU64::REFINEMENTS)
        .refine_if_present::<DecimalI64>(DecimalI64::REFINEMENTS)
        .refine_if_present::<DecimalU128>(DecimalU128::REFINEMENTS)
        .refine_if_present::<DecimalSize>(DecimalSize::REFINEMENTS)
        .refine_if_present::<SafeU64>(SafeU64::REFINEMENTS)
        .refine_if_present::<PositiveSafeU64>(PositiveSafeU64::REFINEMENTS)
}
