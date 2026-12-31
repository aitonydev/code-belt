//! The Python client of a contract, from the same definitions and operation table as the
//! TypeScript: a dataclass for each request and value type, and one method for each operation that
//! the contract names. The calls themselves are the hand-written runtime `sdk/src/python`.
//! Gaps, refusals and what is missing reach a script as the wire objects inside its exception.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::{Map, Value};

mod types;

use types::{Definitions, at};

/// The text of the client of `keys`, from the definitions and the operation table of a contract.
pub(super) fn client(definitions: &Map<String, Value>, table: &Value, keys: &[&str]) -> Result<String, String> {
    let operations = keys
        .iter()
        .map(|key| Operation::read(definitions, table, key))
        .collect::<Result<Vec<_>, _>>()?;
    let roots = |read: fn(&Operation) -> &str| operations.iter().map(read).collect::<Vec<_>>();
    let definitions = Definitions::named(
        definitions,
        &roots(|operation| &operation.request),
        &roots(|operation| &operation.value),
    )?;
    let tool = text(table, "tool")?;
    let mut module = header(tool, table)?;
    module.push_str(&definitions.render()?);
    module.push_str(&class(tool, &definitions, &operations)?);
    Ok(module)
}

struct Operation {
    method: String,
    words: Vec<String>,
    summary: String,
    options: Vec<(String, Vec<Value>)>,
    exit_codes: Option<Value>,
    request: String,
    value: String,
}

impl Operation {
    fn read(definitions: &Map<String, Value>, table: &Value, key: &str) -> Result<Self, String> {
        let entry = at(table, "operations")
            .as_array()
            .and_then(|all| all.iter().find(|entry| at(entry, "key") == key))
            .ok_or_else(|| format!("python: the contract declares no operation {key}"))?;
        let options = at(entry, "hostOptions")
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        Ok(Self {
            method: key.replace('-', "_"),
            words: text(entry, "command")?
                .split(' ')
                .skip(1)
                .map(str::to_owned)
                .collect(),
            summary: text(entry, "summary")?.to_owned(),
            options: options.iter().map(option).collect::<Result<_, _>>()?,
            exit_codes: entry.get("exitCodes").cloned(),
            request: text(entry, "request")?.to_owned(),
            value: types::value_of(definitions, text(entry, "outcome")?)?,
        })
    }
}

fn option(declared: &Value) -> Result<(String, Vec<Value>), String> {
    let values = at(declared, "values")
        .as_array()
        .cloned()
        .unwrap_or_default();
    Ok((text(declared, "name")?.to_owned(), values))
}

fn text<'a>(value: &'a Value, field: &str) -> Result<&'a str, String> {
    at(value, field)
        .as_str()
        .ok_or_else(|| format!("python: {field} is not a string"))
}

fn header(tool: &str, table: &Value) -> Result<String, String> {
    let identity = text(table, "identity")?;
    let exits: Vec<String> = at(table, "exitCodes")
        .as_object()
        .ok_or("python: no exit codes")?
        .iter()
        .map(|(kind, codes)| format!("\"{kind}\": {codes}"))
        .collect();
    let exits = exits.join(", ");
    Ok(format!(
        "# Generated from the contract of {tool} by ait-core. Do not edit; run cargo run --locked -p ait-test.\n\
         \"\"\"The typed client of `{tool}` for scripts. A call returns the complete answer; every other\n\
         ending raises an exception of `ait_runtime`.\"\"\"\n\n\
         from __future__ import annotations\n\n\
         import dataclasses\nimport pathlib\nimport sys\nimport typing\n\n\
         sys.path.append(str(pathlib.Path(__file__).resolve().parents[2] / \"src\" / \"python\"))\n\n\
         from ait_runtime import (  # noqa: E402, F401\n    \
         CallError,\n    Cancelled,\n    ExpectationNotMet,\n    Failed,\n    Incomplete,\n    Process,\n    Refused,\n    \
         Tool,\n    Unavailable,\n    call,\n)\n\n\
         _IDENTITY = \"{identity}\"\n_EXIT_CODES = {{{exits}}}\n"
    ))
}

/// The client class: how the process starts, then one method for each operation.
fn class(tool: &str, definitions: &Definitions<'_>, operations: &[Operation]) -> Result<String, String> {
    let options: BTreeMap<&str, &[Value]> = operations
        .iter()
        .flat_map(|operation| &operation.options)
        .map(|(name, values)| (name.as_str(), values.as_slice()))
        .collect();
    let name = types::camel(tool);
    let mut text = format!(
        "\n\nclass {name}:\n    \"\"\"`{tool}` in the folder `cwd`. `binary` names another executable, `timeout` is in seconds.\"\"\"\n\n    \
         def __init__(\n        self,\n        *,\n        cwd: typing.Optional[str] = None,\n        \
         binary: typing.Optional[str] = None,\n        env: typing.Optional[dict] = None,\n        \
         timeout: typing.Optional[float] = None,\n"
    );
    for (option, values) in &options {
        let _ = writeln!(
            text,
            "        {option}: typing.Optional[{}] = None,",
            types::literal(values)
        );
    }
    text.push_str("    ) -> None:\n        self._process = Process(cwd=cwd, binary=binary, env=env, timeout=timeout)\n");
    text.push_str("        self._tool = Tool(name=\"");
    let _ = writeln!(
        text,
        "{tool}\", identity=_IDENTITY, exit_codes=_EXIT_CODES, types=globals())"
    );
    let held: Vec<String> = options
        .keys()
        .map(|option| format!("\"{option}\": {option}"))
        .collect();
    let _ = writeln!(text, "        self._options = {{{}}}", held.join(", "));
    text.push_str(
        "\n    def _words(self, words: list, declared: list) -> list:\n        \
         set_ = [(name, self._options[name]) for name in declared if self._options[name] is not None]\n        \
         return words + [part for name, value in set_ for part in (f\"--{name}\", value)]\n",
    );
    for operation in operations {
        text.push_str(&method(definitions, operation)?);
    }
    Ok(text)
}

fn method(definitions: &Definitions<'_>, operation: &Operation) -> Result<String, String> {
    let request = definitions.name(&operation.request)?;
    let value = definitions.name(&operation.value)?;
    let fields = definitions.fields(&operation.request)?;
    let parameters: Vec<String> = fields
        .iter()
        .map(|field| format!("        {},", field.declaration()))
        .collect();
    let passed: Vec<String> = fields
        .iter()
        .map(|field| format!("{0}={0}", field.name))
        .collect();
    let words = Value::from(operation.words.clone());
    let declared: Vec<&str> = operation
        .options
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    let declared = Value::from(declared);
    let exit_codes = operation
        .exit_codes
        .as_ref()
        .map_or_else(String::new, |codes| format!(", exit_codes={codes}"));
    Ok(format!(
        "\n    def {method}(\n        self,\n        *,\n{parameters}\n    ) -> {value}:\n        \
         \"\"\"{summary}\"\"\"\n        \
         request = {request}({passed})\n        \
         words = self._words({words}, {declared})\n        \
         return call(self._tool, self._process, words, request, {value_name}{exit_codes})\n",
        method = operation.method,
        parameters = parameters.join("\n"),
        summary = operation.summary,
        passed = passed.join(", "),
        value_name = Value::from(value.as_str()),
    ))
}

/// Every definition that `roots` reach through their references, themselves included.
fn reached(definitions: &Map<String, Value>, roots: &[&str]) -> Result<BTreeSet<String>, String> {
    let mut found = BTreeSet::new();
    let mut open: Vec<String> = roots.iter().map(|root| (*root).to_owned()).collect();
    while let Some(name) = open.pop() {
        let name = types::terminal(definitions, &name)?;
        if found.insert(name.clone()) {
            open.extend(types::references(types::defined(definitions, &name)?));
        }
    }
    Ok(found)
}
