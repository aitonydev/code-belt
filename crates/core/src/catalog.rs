//! A catalog joins independently exported directions without conflating their definitions.
use std::{collections::BTreeMap, fmt::Write as _};

use serde_json::{Map, Value};

/// Keep the existing named request/outcome references. An output type whose input form differs
/// receives a distinct definition name in this combined discovery document; directional files
/// retain the Rust type's own name. No shape is invented here.
pub(crate) fn definitions(input: &Value, output: &Value) -> Result<Map<String, Value>, String> {
    let mut definitions = input
        .get("$defs")
        .and_then(Value::as_object)
        .cloned()
        .ok_or("input has no definitions")?;
    let output = output
        .get("$defs")
        .and_then(Value::as_object)
        .ok_or("output has no definitions")?;
    let names: BTreeMap<String, String> = output
        .keys()
        .map(|name| {
            let distinct = definitions.contains_key(name);
            (
                name.clone(),
                if distinct {
                    format!("{name}Output")
                } else {
                    name.clone()
                },
            )
        })
        .collect();
    for (name, value) in output {
        let target = names
            .get(name)
            .ok_or("an output definition has no catalog name")?;
        let mut value = value.clone();
        rewrite(&mut value, &names);
        if let Some(earlier) = definitions.insert(target.clone(), value.clone())
            && earlier != value
        {
            return Err(format!("catalog definition collision: {target}"));
        }
    }
    Ok(definitions)
}

fn rewrite(value: &mut Value, names: &BTreeMap<String, String>) {
    match value {
        Value::Object(fields) => {
            if let Some(Value::String(reference)) = fields.get_mut("$ref")
                && let Some(name) = reference
                    .strip_prefix("#/$defs/")
                    .and_then(|name| names.get(name))
            {
                *reference = format!("#/$defs/{name}");
            }
            fields.values_mut().for_each(|value| rewrite(value, names));
        }
        Value::Array(values) => values.iter_mut().for_each(|value| rewrite(value, names)),
        _ => {}
    }
}

/// Type-only compatibility facade. Requests use the admitted direction; shared output values
/// use the serialized direction. Both full namespaces remain available for directional callers.
pub(crate) fn facade(name: &str, input: &Value, output: &Value, operations: &Value) -> Result<String, String> {
    let list = operations["operations"]
        .as_array()
        .ok_or("no operation list")?;
    let requests: Vec<&str> = list
        .iter()
        .filter_map(|op| op["request"].as_str())
        .collect();
    let input = input["$defs"]
        .as_object()
        .ok_or("input has no definitions")?;
    let output = output["$defs"]
        .as_object()
        .ok_or("output has no definitions")?;
    let from_input: Vec<&str> = input
        .keys()
        .map(String::as_str)
        .filter(|key| requests.contains(key) || !output.contains_key(*key))
        .collect();
    let from_output: Vec<&str> = output
        .keys()
        .map(String::as_str)
        .filter(|key| !requests.contains(key))
        .collect();
    let mut text = String::from(
        "// Generated from Rust/Serde/Specta. Do not edit.\nexport type * as Input from \"./input/types.ts\";\nexport type * as Output from \"./output/types.ts\";\n",
    );
    let _ = write!(
        text,
        "export type {{ {} }} from \"./input/types.ts\";\nexport type {{ {} }} from \"./output/types.ts\";\n",
        from_input.join(", "),
        from_output.join(", ")
    );
    if list.is_empty() {
        return Ok(text);
    }
    let _ = writeln!(text, "export type {name}Operations = {{");
    for operation in list {
        let (key, request, outcome) = (
            &operation["key"],
            operation["request"].as_str().ok_or("no request name")?,
            operation["outcome"].as_str().ok_or("no outcome name")?,
        );
        let _ = writeln!(
            text,
            "  {key}: {{ request: import(\"./input/types.ts\").{request}; outcome: import(\"./output/types.ts\").{outcome} }};"
        );
    }
    text.push_str("};\n");
    Ok(text)
}
