use super::verdict::Limit;
use super::workspace::WorkspacePath;
use serde::{Deserialize, Serialize};
use specta::Type;

/// What every read answer rests on: the kinds of use it does not judge, and the snapshot of the
/// files it read. Answers that carry both flatten this value, so the wire keeps its fields.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnswerBasis {
    /// The kinds of use or code that this answer does not claim to judge.
    pub limits: Vec<Limit>,
    #[serde(deserialize_with = "evidence_text")]
    #[specta(type = NonEmptyEvidenceText)]
    pub snapshot: String,
}

/// The identity of a program that provides evidence.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Provider {
    /// The name that Code Belt uses for the program, for example `tsrs` or `oxc`.
    #[serde(deserialize_with = "evidence_text")]
    #[specta(type = NonEmptyEvidenceText)]
    pub name: String,
    /// The program's version token, without its banner. `unknown` means it did not report one.
    #[serde(deserialize_with = "evidence_text")]
    #[specta(type = NonEmptyEvidenceText)]
    pub version: String,
}

#[derive(Deserialize, Type)]
#[serde(try_from = "String")]
pub(crate) struct NonEmptyEvidenceText(String);

impl TryFrom<String> for NonEmptyEvidenceText {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.is_empty() {
            return Err("an evidence name, version or snapshot must be nonempty");
        }
        Ok(Self(text))
    }
}

pub(crate) fn evidence_text<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    NonEmptyEvidenceText::deserialize(input).map(|text| text.0)
}

pub(super) fn optional_evidence_text<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    Option::<NonEmptyEvidenceText>::deserialize(input).map(|text| text.map(|text| text.0))
}

pub(super) fn changed_files<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<WorkspacePath>, D::Error> {
    let paths = Vec::deserialize(input)?;
    if paths.is_empty() {
        return Err(serde::de::Error::custom(
            "stale evidence must name a changed file",
        ));
    }
    Ok(paths)
}
