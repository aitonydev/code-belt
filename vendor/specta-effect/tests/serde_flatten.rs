//! Flattened Serde enums must retain their concrete wire shape in generated schemas.

use serde::{Deserialize, Serialize};
use specta::{
    Format, Type, Types,
    datatype::{DataType, Reference},
};
use specta_effect::{Effect, primitives};

#[derive(Deserialize, Serialize, Type)]
#[serde(rename_all = "snake_case")]
enum Basis {
    Structural,
    Explicit,
}

#[derive(Deserialize, Serialize, Type)]
#[serde(rename_all = "snake_case")]
enum Finality {
    Complete,
    Partial,
}

#[derive(Deserialize, Serialize, Type)]
#[serde(tag = "origin", rename_all = "snake_case", deny_unknown_fields)]
enum Speaker {
    Human {
        basis: Basis,
        queued: bool,
    },
    Assistant {
        basis: Basis,
        finality: Finality,
        tool_calls: u32,
    },
    Tool {
        basis: Basis,
    },
    Unknown {
        queued: bool,
    },
}

#[derive(Deserialize, Serialize, Type)]
#[serde(rename_all = "camelCase")]
struct Message {
    id: Option<String>,
    #[serde(flatten)]
    speaker: Speaker,
    started_by: Option<String>,
    shown: String,
}

#[derive(Deserialize, Serialize, Type)]
#[serde(tag = "origin", rename_all = "snake_case", deny_unknown_fields)]
enum GenericSpeaker<T> {
    Tool { basis: T },
}

#[derive(Deserialize, Serialize, Type)]
struct GenericMessage {
    id: String,
    #[serde(flatten)]
    speaker: GenericSpeaker<Basis>,
}

#[derive(Deserialize, Serialize, Type)]
enum ExternalSpeaker {
    Tool { basis: Basis },
}

#[derive(Deserialize, Serialize, Type)]
struct ExternalMessage {
    id: String,
    #[serde(flatten)]
    speaker: ExternalSpeaker,
}

fn serialize_schema<T: Type>() -> Result<String, String> {
    let mut raw = Types::default();
    let root = T::definition(&mut raw);
    let phased = Format::map_types(&specta_serde::PhasesFormat, &raw)
        .map_err(|error| error.to_string())?
        .into_owned();
    let selected =
        specta_serde::select_phase_datatype(&root, &phased, specta_serde::Phase::Serialize);
    let DataType::Reference(Reference::Named(reference)) = selected else {
        return Err("root did not resolve to a named reference".into());
    };
    let body = phased
        .get(&reference)
        .and_then(|named| named.ty.as_ref())
        .ok_or("serialized root has no body")?;
    primitives::inline(&Effect::default(), &phased, body).map_err(|error| error.to_string())
}

#[test]
fn internally_tagged_flatten_expands_variants_and_preserves_strictness_and_references() {
    let schema = serialize_schema::<Message>().expect("the flattened Message is representable");
    assert!(schema.contains("Schema.Union(["), "{schema}");
    assert!(
        schema.contains("origin: Schema.Literal(\"tool\")"),
        "{schema}"
    );
    assert!(
        schema.contains("origin: Schema.Literal(\"assistant\")"),
        "{schema}"
    );
    assert!(
        schema.contains("basis: Schema.suspend(() => BasisSchema)"),
        "{schema}"
    );
    assert!(schema.contains("Schema.StructWithRest("), "{schema}");
    assert!(
        schema.contains("id: Schema.NullOr(Schema.String.pipe"),
        "{schema}"
    );
    assert!(
        schema.contains("startedBy: Schema.NullOr(Schema.String.pipe"),
        "{schema}"
    );
    assert!(schema.contains("shown: Schema.String"), "{schema}");
}

#[test]
fn a_concrete_generic_argument_is_substituted_before_flattening() {
    let schema =
        serialize_schema::<GenericMessage>().expect("the concrete generic is representable");
    assert!(
        schema.contains("basis: Schema.suspend(() => BasisSchema)"),
        "{schema}"
    );
    assert!(!schema.contains("Schema.Generic"), "{schema}");
}

#[test]
fn externally_tagged_flatten_keeps_its_nested_variant_key() {
    let schema = serialize_schema::<ExternalMessage>().expect("the external enum is representable");
    assert!(schema.contains("Tool: Schema.Struct({"), "{schema}");
    assert!(
        schema.contains("basis: Schema.suspend(() => BasisSchema)"),
        "{schema}"
    );
    assert!(schema.contains("id: Schema.String"), "{schema}");
}
