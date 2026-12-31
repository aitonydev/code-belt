//! The generated TypeScript of one tool that no type exporter makes: `rpc.ts`, its operation table
//! and Effect RPC group, and `index.ts`, for `sdk/generated/<tool>/` (design 3 §2). The contract
//! writes them beside its `types.ts` facade, from the operation list it already declared: Specta
//! knows types, not operations, and nothing is parsed that the contract did not write itself.
//!
//! `rpc.ts` holds data and one class: the contract identity, the words after the tool's name, the
//! endings and the reply schema of each operation, and the group of RPCs a transport serves or calls.
//! It starts no process: a transport of `@ait/sdk` does.
mod description;

use serde_json::Value;

const MADE: &str = "Generated from the contract's operation list by ait-core. Do not edit; run cargo run --locked -p ait-test.";

/// One operation of `operations.json`, read.
struct Operation<'a> {
    key: &'a str,
    request: &'a str,
    outcome: &'a str,
    reply: &'a str,
    words: Vec<&'a str>,
    /// The endings the operation declares; none means every ending of an outcome.
    endings: Option<Vec<&'a str>>,
    idempotent: bool,
    exit_codes: Option<&'a Value>,
    /// The options of the command line that sit beside the request: name and values.
    host_options: Vec<(&'a str, String)>,
}

pub(crate) fn files(operations: &Value) -> Result<Vec<(&'static str, String)>, String> {
    let tool = text(operations, "tool")?;
    let identity = text(operations, "identity")?;
    let mut exits = operations
        .get("exitCodes")
        .cloned()
        .ok_or("no host exit table")?;
    exits.sort_all_objects();
    let list = operations
        .get("operations")
        .and_then(Value::as_array)
        .ok_or("operations.json holds no list of operations")?;
    let parsed = list.iter().map(operation).collect::<Result<Vec<_>, _>>()?;
    let (pascal, camel) = (pascal(tool), camel(tool));
    let section = description::Section::read(operations);
    let rpc = rpc(
        tool,
        identity,
        &exits,
        &parsed,
        [&pascal, &camel],
        section.as_ref(),
    );
    Ok(vec![
        ("rpc.ts", rpc),
        (
            "index.ts",
            format!("// {MADE}\nexport type * from \"./types.ts\";\nexport * from \"./rpc.ts\";\n"),
        ),
    ])
}

/// Each name between double quotes.
fn quoted(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| format!("\"{name}\"")).collect()
}

/// The TypeScript type of the options beside one request: each name with the values it takes, or
/// a record that holds none, so that the compiler refuses an option the operation does not declare.
fn option_type(options: &[(&str, String)]) -> String {
    if options.is_empty() {
        return "Record<string, never>".to_owned();
    }
    let fields: Vec<String> = options
        .iter()
        .map(|(name, typed)| format!("\"{name}\"?: {typed}"))
        .collect();
    format!("{{ {} }}", fields.join("; "))
}

/// The three lines that one operation adds: its entry in the call types, in the operation
/// table and in the RPC group.
fn rows(operation: &Operation<'_>, exits: &Value) -> (String, String, String) {
    let Operation { key, request, outcome, reply, .. } = operation;
    let all: Vec<&str> = exits
        .as_object()
        .into_iter()
        .flatten()
        .map(|(kind, _)| kind.as_str())
        .filter(|kind| *kind != "protocol_error")
        .collect();
    let kinds = quoted(&operation.endings.clone().unwrap_or(all));
    let result = if operation.endings.is_some() {
        format!("Extract<{outcome}, {{ kind: {} }}>", kinds.join(" | "))
    } else {
        (*outcome).to_owned()
    };
    let words = quoted(&operation.words);
    let option_names: Vec<&str> = operation
        .host_options
        .iter()
        .map(|(name, _)| *name)
        .collect();
    let option_type = option_type(&operation.host_options);
    let option_names = quoted(&option_names);
    let exit_codes = operation
        .exit_codes
        .map_or_else(String::new, |codes| format!("exitCodes: {codes}, "));
    (
        format!("  \"{key}\": {{ request: {request}; result: {result} | ProtocolError; options: {option_type} }};\n"),
        format!(
            "    \"{key}\": {{ words: [{}], endings: [{}], idempotent: {}, options: [{}], {exit_codes}reply: {reply}Schema }},\n",
            words.join(", "),
            kinds.join(", "),
            operation.idempotent,
            option_names.join(", ")
        ),
        format!("  Rpc.make(\"{key}\", {{ payload: {request}Schema, success: {outcome}Schema, error: CallError }}),\n"),
    )
}

fn rpc(
    tool: &str,
    identity: &str,
    exits: &Value,
    operations: &[Operation<'_>],
    [pascal, camel]: [&str; 2],
    section: Option<&description::Section<'_>>,
) -> String {
    let mut types = vec!["ProtocolError".to_owned()];
    let (mut requests, mut outcomes) = (Vec::new(), Vec::new());
    if let Some([kind, section_type, schema, section_schema]) = section.map(description::Section::imports) {
        types.extend([kind, section_type]);
        outcomes.extend([schema, section_schema]);
    }
    let alias = section.map_or_else(String::new, |section| section.alias(pascal));
    let entry = section.map_or_else(String::new, description::Section::entry);
    let tool_type = if section.is_some() {
        format!("{pascal}Calls, {pascal}Description")
    } else {
        format!("{pascal}Calls")
    };
    let (mut calls, mut table, mut group) = (String::new(), String::new(), String::new());
    for operation in operations {
        types.extend([operation.request.to_owned(), operation.outcome.to_owned()]);
        requests.push(format!("{}Schema", operation.request));
        outcomes.push(format!("{}Schema", operation.outcome));
        outcomes.push(format!("{}Schema", operation.reply));
        let (call, entry, rpc) = rows(operation, exits);
        calls.push_str(&call);
        table.push_str(&entry);
        group.push_str(&rpc);
    }
    let (types, requests, outcomes) = (unique(types), unique(requests), unique(outcomes));
    format!(
        "// {MADE}\nimport {{ Rpc, RpcGroup }} from \"effect/rpc\";\nimport {{ CallError }} from \"../../src/core/errors.ts\";\nimport type {{ Tool }} from \"../../src/core/tool.ts\";\nimport {{ {requests} }} from \"./input/schemas.ts\";\nimport {{ {outcomes} }} from \"./output/schemas.ts\";\nimport type {{ {types} }} from \"./types.ts\";\n\n/** The request and the result of each operation, by its key. */\nexport type {pascal}Calls = {{\n{calls}}};\n{alias}\n/** The contract of `{tool}` as data: what a transport needs to call it. */\nexport const {camel}: Tool<{tool_type}> = {{\n  tool: \"{tool}\",\n  identity: \"{identity}\",\n  exitCodes: {exits},\n{entry}  operations: {{\n{table}  }},\n}};\n\n/** The operations of `{tool}` as an Effect RPC group; a transport that speaks RPC serves or calls it. */\nexport class {pascal}Rpcs extends RpcGroup.make(\n{group}) {{}}\n",
        requests = requests.join(", "),
        outcomes = outcomes.join(", "),
        types = types.join(", "),
    )
}

fn unique(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names.dedup();
    names
}

fn operation(value: &Value) -> Result<Operation<'_>, String> {
    // A word in angle brackets is a placeholder of a person's command, not a word of it.
    let words = text(value, "command")?
        .split_whitespace()
        .skip(1)
        .filter(|word| !word.starts_with('<'))
        .collect();
    let endings = value
        .get("endings")
        .and_then(Value::as_array)
        .map(|kinds| kinds.iter().filter_map(Value::as_str).collect());
    Ok(Operation {
        key: text(value, "key")?,
        request: text(value, "request")?,
        outcome: text(value, "outcome")?,
        reply: text(value, "reply")?,
        words,
        endings,
        idempotent: value
            .get("idempotent")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        exit_codes: value.get("exitCodes"),
        host_options: host_options(value),
    })
}

/// The `hostOptions` of an operation: each name with the TypeScript type of the value it takes.
fn host_options(value: &Value) -> Vec<(&str, String)> {
    value
        .get("hostOptions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|option| Some((option.get("name")?.as_str()?, option_value_type(option)?)))
        .collect()
}

/// A choice is its words, an integer a number and a path a string.
fn option_value_type(option: &Value) -> Option<String> {
    match option.get("kind").and_then(Value::as_str) {
        Some("integer") => Some("number".to_owned()),
        Some("path") => Some("string".to_owned()),
        _ => {
            let values: Vec<&str> = option
                .get("values")?
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .collect();
            Some(quoted(&values).join(" | "))
        }
    }
}

fn text<'v>(value: &'v Value, key: &str) -> Result<&'v str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("operations.json has no {key}"))
}

/// `system-one` is `SystemOne`.
fn pascal(tool: &str) -> String {
    tool.split('-')
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect()
}

/// `system-one` is `systemOne`.
fn camel(tool: &str) -> String {
    let name = pascal(tool);
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::{camel, pascal};

    #[test]
    fn a_tool_name_of_several_words_becomes_one_name_in_each_case() {
        assert_eq!(pascal("system-one"), "SystemOne");
        assert_eq!(camel("system-one"), "systemOne");
        assert_eq!(camel("code"), "code");
    }
}
