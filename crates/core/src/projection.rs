//! Direction selection and thin policy adapters around the pinned shape exporters.
use crate::{Refinement, contract::Policies};
use serde_json::{Value, json};
use specta::{
    Format, Types,
    datatype::{DataType, Reference},
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

type NamedPolicies = BTreeMap<String, Vec<Refinement>>;

struct Formatted;
impl Format for Formatted {
    fn map_types<'a>(&'a self, types: &Types) -> Result<Cow<'a, Types>, specta::FormatError> {
        Ok(Cow::Owned(types.clone()))
    }
    fn map_type<'a>(&'a self, _types: &Types, dt: &DataType) -> Result<Cow<'a, DataType>, specta::FormatError> {
        Ok(Cow::Owned(dt.clone()))
    }
}

pub(crate) fn names(types: &Types) -> Result<Vec<String>, String> {
    let phased = Format::map_types(&specta_serde::PhasesFormat, types).map_err(|e| e.to_string())?;
    types
        .into_sorted_iter()
        .filter(|named| named.ty.is_some())
        .map(|named| {
            let Reference::Named(reference) = named.reference(Vec::new()) else {
                return Err("a named definition returned an opaque reference".to_owned());
            };
            phased
                .get(&reference)
                .map(|named| named.name.to_string())
                .ok_or_else(|| "phase selection lost a named Rust definition".to_owned())
        })
        .collect()
}

pub(crate) fn files(types: &Types, policies: &Policies, phase: specta_serde::Phase) -> Result<[String; 3], String> {
    let phased = Format::map_types(&specta_serde::PhasesFormat, types)
        .map_err(|e| e.to_string())?
        .into_owned();
    let policies = mapped_policies(&phased, policies, phase);
    let mut mapped = phased.clone();
    mapped.iter_mut(|named| {
        if let Some(dt) = &mut named.ty {
            *dt = specta_serde::select_phase_datatype(dt, &phased, phase);
        }
    });
    let declarations = specta_typescript::Typescript::default()
        .export(&mapped, Formatted)
        .map_err(|e| format!("TypeScript: {e}"))?;
    let mut declarations = declarations
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    declarations.push('\n');
    let mut schema = schema(&mapped, &policies).map_err(|e| format!("JSON Schema: {e}"))?;
    schema.sort_all_objects();
    let schemas = effect_schemas(&mapped, &policies).map_err(|e| format!("Effect Schema: {e}"))?;
    let mut schema = serde_json::to_string_pretty(&schema).map_err(|e| e.to_string())?;
    schema.push('\n');
    Ok([declarations, schema, schemas])
}

fn schema(types: &Types, policies: &NamedPolicies) -> Result<Value, String> {
    // JSON Schema counts even non-exported inline placeholders when qualifying duplicate
    // names. Hide those implementation-only names, so a retained concrete Rust alias (for
    // example Effected) keeps the same public name as the other exporters.
    let mut schema_types = types.clone();
    schema_types.iter_mut(|named| {
        if named.ty.is_none() {
            named.name = format!("$inline${}", named.name).into();
        }
    });
    let mut schema = specta_jsonschema::JsonSchema::default()
        .allow_additional_properties(true)
        .export_value(&schema_types, Formatted)
        .map_err(|e| e.to_string())?;
    let definitions = schema
        .get_mut("$defs")
        .and_then(Value::as_object_mut)
        .ok_or("exporter omitted definitions")?;
    let original = definitions.clone();
    for (name, definition) in definitions.iter_mut() {
        let Some(refinements) = policies.get(name) else {
            continue;
        };
        if let Some(invalid) = refinements.iter().find(|refinement| {
            refinement.rules.is_empty() || !has_path(definition, &original, refinement.path, &mut BTreeSet::new())
        }) {
            return Err(format!(
                "{name}: empty rules or unknown field path {:?}",
                invalid.path
            ));
        }
        let rules: Vec<Value> = std::iter::once(definition.clone())
            .chain(refinements.iter().map(Refinement::schema))
            .collect();
        *definition = json!({"allOf": rules});
    }
    Ok(schema)
}

fn has_path(
    schema: &Value,
    definitions: &serde_json::Map<String, Value>,
    path: &[&str],
    visited: &mut BTreeSet<(String, usize)>,
) -> bool {
    let Some((first, rest)) = path.split_first() else {
        return true;
    };
    let direct = schema
        .get("properties")
        .and_then(|fields| fields.get(*first))
        .is_some_and(|field| has_path(field, definitions, rest, visited));
    let reference = schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|r| r.strip_prefix("#/$defs/"));
    let alias = reference
        .filter(|name| visited.insert(((*name).to_owned(), path.len())))
        .and_then(|name| definitions.get(name))
        .is_some_and(|target| has_path(target, definitions, path, visited));
    direct
        || alias
        || ["allOf", "anyOf", "oneOf"]
            .iter()
            .filter_map(|key| schema.get(*key).and_then(Value::as_array))
            .flatten()
            .any(|variant| has_path(variant, definitions, path, visited))
}

/// The Effect Schema file: the stock exporter's schema of every named type, with the owner's
/// refinements applied to the types that have them.
fn effect_schemas(types: &Types, policies: &NamedPolicies) -> Result<String, String> {
    let exporter = effect_exporter(policies);
    let mut schemas = types.clone();
    for (name, expression) in refined_expressions(types, policies, &exporter)? {
        let mut found = false;
        schemas.iter_mut(|named| {
            if named.name.as_ref() == name {
                named.ty = Some(DataType::Reference(specta_effect::define(
                    expression.clone(),
                )));
                found = true;
            }
        });
        if !found {
            return Err(format!("{name} refinement has no exported datatype"));
        }
    }
    exporter
        .export(&schemas, Formatted)
        .map_err(|error| error.to_string())
}

/// The exporter: each schema is typed by its declaration in `./types.ts`, and the file holds the
/// helper that the refinements of a field path or of ordered fields call.
fn effect_exporter(policies: &NamedPolicies) -> specta_effect::Effect {
    let exporter = specta_effect::Effect::default()
        .framework_prelude("import { Schema } from \"effect\";\nimport type * as Wire from \"./types.ts\";")
        .type_namespace("Wire");
    let needs_wire_field = policies.values().flatten().any(|refinement| {
        !refinement.path.is_empty()
            || refinement.rules.iter().any(|rule| {
                matches!(
                    rule,
                    crate::Rule::OrderedFields { .. } | crate::Rule::OrderedPositions { .. }
                )
            })
    });
    if needs_wire_field {
        exporter.with_raw(
            "function $wireField(value: unknown, key: string): unknown { return typeof value === \"object\" && value !== null ? Reflect.get(value, key) : undefined; }",
        )
    } else {
        exporter
    }
}

/// The schema of each refined type, with its rules as checks, by the name of the type.
fn refined_expressions(
    types: &Types,
    policies: &NamedPolicies,
    exporter: &specta_effect::Effect,
) -> Result<Vec<(String, String)>, String> {
    types
        .into_sorted_iter()
        .filter_map(|named| Some((named, policies.get(named.name.as_ref())?)))
        .map(|(named, rules)| {
            let name = named.name.to_string();
            if !named.generics.is_empty() {
                return Err(format!(
                    "{name} is generic and cannot own a concrete refinement"
                ));
            }
            let body = named
                .ty
                .as_ref()
                .ok_or_else(|| format!("{name} has a refinement but no datatype"))?;
            let expression = specta_effect::primitives::inline(exporter, types, body).map_err(|error| error.to_string())?;
            Ok((name, crate::refinement::effect(expression, rules)?))
        })
        .collect()
}

fn mapped_policies(phased: &Types, policies: &Policies, phase: specta_serde::Phase) -> NamedPolicies {
    policies
        .iter()
        .flat_map(|(owner, rules)| {
            let original = DataType::Reference(owner.clone());
            let selected = specta_serde::select_phase_datatype(&original, phased, phase);
            [original, selected].into_iter().filter_map(move |target| {
                let DataType::Reference(Reference::Named(reference)) = target else {
                    return None;
                };
                Some((phased.get(&reference)?.name.to_string(), rules.clone()))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn generated_typescript_has_no_trailing_formatting_whitespace() {
        #[derive(serde::Serialize, serde::Deserialize, specta::Type)]
        #[serde(rename_all = "snake_case")]
        enum Provenance {
            /// Reported directly by the provider.
            Exact,
            /// Derived from another recorded value.
            Derived,
        }
        let _ = (Provenance::Exact, Provenance::Derived);
        let files = crate::ContractBuilder::new("example", "Example", "example")
            .value::<Provenance>("Provenance")
            .files()
            .expect("valid contract");
        for (name, text) in files.into_iter().filter(|(name, _)| {
            std::path::Path::new(name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("ts"))
        }) {
            assert!(
                text.lines().all(|line| line == line.trim_end()),
                "{name} has trailing whitespace"
            );
        }
    }
}
