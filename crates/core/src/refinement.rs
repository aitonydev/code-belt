//! Portable value rules declared by the Rust owner, independent of transport.
#[cfg(feature = "export")]
use std::borrow::Cow;

use serde::Serialize;
#[cfg(feature = "export")]
use serde_json::{Value, json};

/// A rule of a native wire value. JSON Schema records relationships it cannot enforce.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "rule", content = "value", rename_all = "camelCase")]
pub enum Rule {
    /// A finite numeric interval. Integer codecs also reject fractional numbers.
    Number {
        minimum: i64,
        maximum: i64,
        integer: bool,
    },
    MinLength(usize),
    MaxLength(usize),
    MinItems(usize),
    Pattern(&'static str),
    /// Equality of scalar items (the owning field must hold scalars).
    UniqueScalars,
    Literal(&'static str),
    Finite,
    /// Canonical decimal text, bounded by the native integer's exact limits.
    Decimal {
        maximum: &'static str,
        negative: &'static str,
    },
    /// Two numeric fields of the same object, when present, must be in this order.
    OrderedFields {
        first: &'static str,
        last: &'static str,
    },
    /// Two line and column positions, with the second strictly after the first.
    OrderedPositions {
        first: &'static str,
        last: &'static str,
    },
}

/// Rules of a named value, or of a field path within it. Missing and null paths are left to
/// the derived structural schema; a portable refinement never makes an optional field required.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Refinement {
    pub path: &'static [&'static str],
    pub rules: &'static [Rule],
}

/// Applies Rust-owned refinement predicates to the generated Effect Schema value.
#[cfg(feature = "export")]
pub(crate) fn effect(expression: String, refinements: &[Refinement]) -> Result<String, String> {
    let checks = refinements
        .iter()
        .map(Refinement::filter)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    if checks.is_empty() {
        return Ok(expression);
    }
    let checked = |schema: &str| format!("{schema}.pipe(Schema.check({}))", checks.join(", "));
    // A suspended reference takes no check itself, so the check goes onto what it refers to.
    Ok(expression
        .strip_prefix("Schema.suspend(() => ")
        .and_then(|inner| inner.strip_suffix(')'))
        .map_or_else(
            || checked(&expression),
            |inner| format!("Schema.suspend(() => {})", checked(inner)),
        ))
}

#[cfg(feature = "export")]
impl Refinement {
    pub(crate) fn schema(&self) -> Value {
        let parts: Vec<Value> = self
            .rules
            .iter()
            .map(|rule| Value::Object(rule.keywords()))
            .collect();
        // Rules are conjunctions. Merging keyword maps would make a later, weaker constraint
        // overwrite an earlier one (for example finite number after integer).
        let schema = if let [one] = parts.as_slice() {
            one.clone()
        } else {
            json!({"allOf": parts})
        };
        self.path.iter().rev().fold(
            schema,
            |schema, field| json!({ "properties": { *field: schema } }),
        )
    }

    /// The Effect filter of this refinement: the rules, on the value at its path. A path that is
    /// absent or null passes, because a refinement never makes an optional field required.
    fn filter(&self) -> Result<String, serde_json::Error> {
        let checks = self
            .rules
            .iter()
            .map(Rule::predicate)
            .collect::<Vec<_>>()
            .join(" && ");
        if self.path.is_empty() {
            return Ok(format!("Schema.makeFilter((value: unknown) => {checks})"));
        }
        let path = serde_json::to_string(self.path)?;
        Ok(format!(
            "Schema.makeFilter((input: unknown) => {{ const value = {path}.reduce<unknown>($wireField, input); return value == null || ({checks}); }})"
        ))
    }
}

#[cfg(feature = "export")]
impl Rule {
    fn ordering(&self) -> (&'static str, &'static str) {
        match self {
            Self::OrderedFields { .. } => (
                "x-ait-ordered-fields",
                "((a, b) => typeof a !== \"number\" || typeof b !== \"number\" || a <= b)",
            ),
            Self::OrderedPositions { .. } => (
                "x-ait-ordered-positions",
                r#"((a, b) => {
const aLine = $wireField(a, "line"), bLine = $wireField(b, "line");
const aColumn = $wireField(a, "column"), bColumn = $wireField(b, "column");
return typeof aLine === "number" && typeof bLine === "number" &&
  typeof aColumn === "number" && typeof bColumn === "number" &&
  (aLine < bLine || (aLine === bLine && aColumn < bColumn));
})"#,
            ),
            _ => unreachable!("only ordering rules compare fields"),
        }
    }

    fn text_pattern(&self) -> (Cow<'static, str>, &'static str, Option<&'static str>) {
        match self {
            Self::Pattern(pattern) => ((*pattern).into(), "typeof value !== \"string\" ||", None),
            Self::Decimal { maximum, negative } => (
                crate::decimal_pattern::pattern(maximum, negative).into(),
                "typeof value === \"string\" &&",
                Some("string"),
            ),
            _ => unreachable!("only regular expression rules have a pattern"),
        }
    }

    fn keywords(&self) -> serde_json::Map<String, Value> {
        let value = match self {
            Self::Number { minimum, maximum, integer } => {
                json!({ "type": if *integer { "integer" } else { "number" }, "minimum": minimum, "maximum": maximum })
            }
            Self::MinLength(n) => json!({"minLength": n}),
            Self::MaxLength(n) => json!({"maxLength": n}),
            Self::MinItems(n) => json!({"minItems": n}),
            Self::Pattern(_) | Self::Decimal { .. } => {
                let (pattern, _, kind) = self.text_pattern();
                [("pattern", json!(pattern))]
                    .into_iter()
                    .chain(kind.map(|kind| ("type", json!(kind))))
                    .collect()
            }
            Self::UniqueScalars => json!({"uniqueItems": true}),
            Self::Literal(value) => json!({"const": value}),
            Self::Finite => json!({"type": "number"}),
            Self::OrderedFields { first, last } | Self::OrderedPositions { first, last } => {
                let (keyword, _) = self.ordering();
                json!({ (keyword): [first, last] })
            }
        };
        value.as_object().cloned().unwrap_or_default()
    }

    fn predicate(&self) -> String {
        match self {
            Self::Number { minimum, maximum, integer } => format!(
                "(typeof value === \"number\" && Number.isFinite(value) && value >= {minimum} && value <= {maximum} && ({} || Number.isInteger(value)))",
                !integer
            ),
            Self::MinLength(n) => {
                format!("(typeof value !== \"string\" || Array.from(value).length >= {n})")
            }
            Self::MaxLength(n) => {
                format!("(typeof value !== \"string\" || Array.from(value).length <= {n})")
            }
            Self::MinItems(n) => format!("(!Array.isArray(value) || value.length >= {n})"),
            Self::Pattern(_) | Self::Decimal { .. } => {
                let (pattern, guard, _) = self.text_pattern();
                format!("({guard} new RegExp({}).test(value))", json!(pattern))
            }
            Self::UniqueScalars => "(!Array.isArray(value) || new Set(value).size === value.length)".to_owned(),
            Self::Literal(value) => format!("value === {}", json!(value)),
            Self::Finite => "(typeof value === \"number\" && Number.isFinite(value))".to_owned(),
            Self::OrderedFields { first, last } | Self::OrderedPositions { first, last } => {
                let (_, compare) = self.ordering();
                format!(
                    "{compare}($wireField(value, {}), $wireField(value, {}))",
                    json!(first),
                    json!(last)
                )
            }
        }
    }
}
