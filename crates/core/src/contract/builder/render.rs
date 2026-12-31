//! The rendering of a contract builder: the exporters turn its registered Rust types into the
//! generated files. Only the generator and the freshness test need them, so an executable that
//! embeds its files does not compile this module (feature `export`).
use serde_json::{Map, Value, json};

use super::ContractBuilder;

impl ContractBuilder {
    /// The contract as data, made from the registered types: what an executable embeds.
    #[must_use]
    pub fn build(self) -> crate::Contract {
        crate::Contract::rendered(self.operations(), self.schema())
    }

    /// All maintained artifacts, including directional projections and type-only facade.
    pub fn files(&self) -> Result<Vec<(&'static str, String)>, String> {
        let mut files = self.projections()?;
        let read = |path| -> Result<Value, String> {
            serde_json::from_str(
                &files
                    .iter()
                    .find(|(name, _)| *name == path)
                    .ok_or("missing projection")?
                    .1,
            )
            .map_err(|e| e.to_string())
        };
        let (input, output) = (read("input/schema.json")?, read("output/schema.json")?);
        let schema = self.catalog(&input, &output)?;
        let operations = self.operations_with_identity(&input, &output);
        let types = crate::catalog::facade(
            self.name,
            &input,
            &output,
            &serde_json::from_str(&operations).map_err(|e| e.to_string())?,
        )?;
        files.extend([("schema.json", schema), ("types.ts", types)]);
        files.extend(self.python_client(&input, &output, &operations)?);
        if !self.operations.is_empty() {
            files.extend(crate::rpc::files(
                &serde_json::from_str(&operations).map_err(|e| e.to_string())?,
            )?);
            files.push(("operations.json", operations));
        }
        Ok(files)
    }

    fn python_client(&self, input: &Value, output: &Value, operations: &str) -> Result<Option<(&'static str, String)>, String> {
        let Some((file, keys)) = self.python else {
            return Ok(None);
        };
        let definitions = crate::catalog::definitions(input, output)?;
        let table = serde_json::from_str(operations).map_err(|e| e.to_string())?;
        Ok(Some((
            file,
            super::python::client(&definitions, &table, keys)?,
        )))
    }

    /// Directional TypeScript, JSON Schema and Effect Schema from the same registered Rust graph.
    /// This method refuses unsupported wire shapes instead of converting wide integers.
    pub fn projections(&self) -> Result<Vec<(&'static str, String)>, String> {
        use crate::projection::files;
        use specta_serde::Phase;
        if !self.refinement_faults.is_empty() {
            return Err(self.refinement_faults.join("; "));
        }
        let input = files(&self.input, &self.policies, Phase::Deserialize)?;
        let output = files(&self.output, &self.policies, Phase::Serialize)?;
        let names = [
            "input/types.ts",
            "input/schema.json",
            "input/schemas.ts",
            "output/types.ts",
            "output/schema.json",
            "output/schemas.ts",
        ];
        Ok(names
            .into_iter()
            .zip(input.into_iter().chain(output))
            .collect())
    }

    /// The text of `generated/schema.json`.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "a declared contract must have qualified wire projections; generators return the detailed error through files"
    )]
    pub fn schema(self) -> String {
        self.files()
            .expect("contract projections must be qualified")
            .into_iter()
            .find(|(path, _)| *path == "schema.json")
            .expect("files includes the catalog")
            .1
    }

    fn catalog(&self, input: &Value, output: &Value) -> Result<String, String> {
        let reference = |name: &str| json!({ "$ref": format!("#/$defs/{name}") });
        let mut properties = Map::new();
        for operation in &self.operations {
            properties.insert(
                operation.key.to_owned(),
                json!({
                    "description": operation.summary,
                    "type": "object",
                    "properties": {
                        "request": reference(&operation.request),
                        "outcome": reference(&operation.outcome),
                    },
                    "required": ["request", "outcome"],
                    "additionalProperties": false,
                }),
            );
        }
        for (key, name) in &self.values {
            properties.insert((*key).to_owned(), reference(name));
        }
        let keys: Vec<&str> = self
            .operations
            .iter()
            .map(|operation| operation.key)
            .collect();
        let mut definitions = crate::catalog::definitions(input, output)?;
        for operation in &self.operations {
            if let Some(Value::Object(fields)) = definitions.get_mut(&operation.outcome) {
                fields.insert(
                    "description".to_owned(),
                    format!(
                        "How one call of `{}` ends. A caller reads `kind` first.",
                        operation.command
                    )
                    .into(),
                );
            }
        }
        Ok(file(json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "title": format!("{}Operations", self.name),
            "description": format!(
                "Each operation of {}, with its request and its outcome. Made from the Rust types of the crate {}; not edited by hand.",
                self.name, self.crate_name
            ),
            "type": "object",
            "properties": properties,
            "required": keys,
            "additionalProperties": false,
            "$defs": definitions,
            "x-rust-types": crate::projection::names(&self.input)?.into_iter().chain(crate::projection::names(&self.output)?).collect::<std::collections::BTreeSet<_>>(),
        })))
    }

    /// The text of `generated/operations.json`.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "a host serves only a contract whose projections qualify; files returns detailed errors"
    )]
    pub fn operations(&self) -> String {
        let files = self
            .projections()
            .expect("contract projections must be qualified");
        let read = |name| {
            serde_json::from_str(
                &files
                    .iter()
                    .find(|(path, _)| *path == name)
                    .expect("direction exists")
                    .1,
            )
            .expect("schema is JSON")
        };
        self.operations_with_identity(&read("input/schema.json"), &read("output/schema.json"))
    }

    fn operations_with_identity(&self, input: &Value, output: &Value) -> String {
        use sha2::{Digest, Sha256};
        use std::fmt::Write as _;
        let mut descriptor = self.operation_list();
        descriptor.insert("protocol".to_owned(), json!(crate::ProtocolVersion::V1));
        if let Some((section, name)) = &self.description {
            descriptor.insert(
                "description".to_owned(),
                json!({"section": section, "type": name}),
            );
        }
        let mut exits = Map::new();
        for kind in crate::OutcomeKind::ALL {
            let mut codes = vec![crate::exit_code(kind)];
            if kind == crate::OutcomeKind::Answered {
                codes.push(crate::EXPECTATION_NOT_MET_EXIT);
            }
            exits.insert(kind.as_str().to_owned(), json!(codes));
        }
        exits.insert(
            "protocol_error".to_owned(),
            json!([crate::PROTOCOL_ERROR_EXIT]),
        );
        descriptor.insert("exitCodes".to_owned(), exits.into());
        let bytes = file(json!({"declaration": descriptor, "input": input, "output": output}));
        let digest = Sha256::digest(bytes.as_bytes())
            .iter()
            .fold(String::new(), |mut text, byte| {
                let _ = write!(text, "{byte:02x}");
                text
            });
        descriptor.insert(
            "identity".to_owned(),
            json!(format!("ait.contract/1:{digest}")),
        );
        file(descriptor.into())
    }

    fn operation_list(&self) -> Map<String, Value> {
        let list: Vec<Value> = self
            .operations
            .iter()
            .map(|operation| {
                let mut entry = json!({
                    "key": operation.key,
                    "command": operation.command,
                    "summary": operation.summary,
                    "request": operation.request,
                    "outcome": operation.outcome,
                    "reply": operation.reply,
                });
                if let Some(fields) = entry.as_object_mut() {
                    fields.extend(operation.declared.clone());
                }
                entry
            })
            .collect();
        Map::from_iter([
            ("tool".to_owned(), json!(self.tool)),
            ("operations".to_owned(), list.into()),
        ])
    }
}

#[expect(
    clippy::expect_used,
    reason = "a serde_json::Value has string keys only, so serde_json always writes it"
)]
fn file(mut value: Value) -> String {
    value.sort_all_objects();
    let mut text = serde_json::to_string_pretty(&value).expect("a JSON value is text");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    #[test]
    fn generated_json_orders_nested_keys_independently_of_insertion_order() {
        let value = serde_json::json!({"z": [{"b": 1, "a": 2}], "a": true});
        let expected = "{\n  \"a\": true,\n  \"z\": [\n    {\n      \"a\": 2,\n      \"b\": 1\n    }\n  ]\n}\n";
        assert_eq!(super::file(value), expected);
    }
}
