//! JSON Schema definitions as Python types. An object is a dataclass; alternatives that each hold
//! one constant field are a dataclass each under one union; anything else is an alias. A request
//! type and a value type of one Rust name are one Python type when they render alike.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::{Map, Value};

use super::reached;

/// The names a generated module already uses, which no definition may take.
const TAKEN: [&str; 11] = [
    "CallError",
    "Cancelled",
    "ExpectationNotMet",
    "Failed",
    "Incomplete",
    "Process",
    "Refused",
    "Tool",
    "Unavailable",
    "call",
    "typing",
];

const KEYWORDS: [&str; 36] = [
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal", "not", "or",
    "pass", "raise", "return", "self", "try", "while", "with", "yield",
];

/// The Python type of each JSON type that holds no other.
const PLAIN: [(&str, &str); 4] = [
    ("string", "str"),
    ("integer", "int"),
    ("number", "float"),
    ("boolean", "bool"),
];

pub(super) struct Definitions<'a> {
    all: &'a Map<String, Value>,
    /// The Python name of each definition that the client needs.
    names: BTreeMap<String, String>,
}

/// One field of a dataclass.
pub(super) struct Field {
    pub(super) name: String,
    wire: String,
    annotation: String,
    /// What the field holds when the caller gives nothing; a required field has none.
    default: Option<String>,
}

impl Field {
    pub(super) fn declaration(&self) -> String {
        match &self.default {
            Some(default) => format!("{}: {} = {default}", self.name, self.annotation),
            None => format!("{}: {}", self.name, self.annotation),
        }
    }
}

/// What an object holds at `key`, and null where it holds nothing.
pub(super) fn at<'a>(node: &'a Value, key: &str) -> &'a Value {
    node.get(key).unwrap_or(&Value::Null)
}

pub(super) fn defined<'a>(all: &'a Map<String, Value>, name: &str) -> Result<&'a Value, String> {
    all.get(name)
        .ok_or_else(|| format!("python: no definition {name}"))
}

/// The definition that `name` stands for, past every definition that only refers to another.
pub(super) fn terminal(all: &Map<String, Value>, name: &str) -> Result<String, String> {
    match at(shape(defined(all, name)?), "$ref").as_str() {
        Some(reference) => terminal(all, last(reference)),
        None => Ok(name.to_owned()),
    }
}

/// The type without the constraints that `allOf` adds to it.
fn shape(node: &Value) -> &Value {
    match at(node, "allOf").as_array().and_then(|parts| parts.first()) {
        Some(first) => shape(first),
        None => node,
    }
}

fn last(reference: &str) -> &str {
    reference.rsplit('/').next().unwrap_or(reference)
}

/// The names that a definition refers to.
pub(super) fn references(node: &Value) -> Vec<String> {
    match node {
        Value::Object(fields) => fields
            .iter()
            .flat_map(|(key, value)| match (key.as_str(), value.as_str()) {
                ("$ref", Some(reference)) => vec![last(reference).to_owned()],
                _ => references(value),
            })
            .collect(),
        Value::Array(items) => items.iter().flat_map(references).collect(),
        _ => Vec::new(),
    }
}

/// The type of the value of an answered outcome.
pub(super) fn value_of(all: &Map<String, Value>, outcome: &str) -> Result<String, String> {
    let outcome = terminal(all, outcome)?;
    let value = at(shape(defined(all, &outcome)?), "anyOf")
        .as_array()
        .and_then(|endings| {
            endings
                .iter()
                .find(|ending| constant(ending, "kind") == Some("answered"))
        })
        .map(|answered| at(at(answered, "properties"), "value"))
        .ok_or_else(|| format!("python: {outcome} has no answered value"))?;
    let named = at(value, "$ref")
        .as_str()
        .map(last)
        .or_else(|| alike(all, value))
        .ok_or_else(|| format!("python: {outcome} has no answered value of a named type"))?;
    terminal(all, named)
}

/// The definition with the alternatives of a type that is written in place, such as the planned or
/// applied value of a change.
fn alike<'a>(all: &'a Map<String, Value>, node: &Value) -> Option<&'a str> {
    let alternatives = node.get("anyOf")?;
    all.iter()
        .find(|(_, definition)| definition.get("anyOf") == Some(alternatives))
        .map(|(name, _)| name.as_str())
}

/// The Python name of a definition, before two that differ are told apart.
fn base(name: &str) -> &str {
    [
        "_SerializeOutput",
        "_DeserializeOutput",
        "_Serialize",
        "_Deserialize",
        "Output",
    ]
    .iter()
    .find_map(|suffix| name.strip_suffix(suffix))
    .unwrap_or(name)
}

/// `typing.Literal[...]` of constant values.
pub(super) fn literal(values: &[Value]) -> String {
    let values: Vec<String> = values.iter().map(Value::to_string).collect();
    format!("typing.Literal[{}]", values.join(", "))
}

pub(super) fn camel(word: &str) -> String {
    word.split(['_', '-'])
        .map(|part| {
            let mut part = part.to_owned();
            if let Some(first) = part.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            part
        })
        .collect()
}

fn snake(wire: &str) -> String {
    let mut name = String::new();
    for letter in wire.chars() {
        if letter.is_ascii_uppercase() {
            name.push('_');
        }
        name.push(letter.to_ascii_lowercase());
    }
    if KEYWORDS.contains(&name.as_str()) {
        name.push('_');
    }
    name
}

fn docstring(node: &Value) -> String {
    let Some(description) = at(node, "description").as_str() else {
        return String::new();
    };
    let text = description
        .trim()
        .replace('\\', "\\\\")
        .replace("\"\"\"", "'''");
    let lines: Vec<String> = text
        .lines()
        .map(|line| format!("    {}", line.trim()).trim_end().to_owned())
        .collect();
    format!("    \"\"\"{}\"\"\"\n", lines.join("\n").trim_start())
}

/// The constant string of one property of an object type.
fn constant<'a>(node: &'a Value, property: &str) -> Option<&'a str> {
    at(at(at(node, "properties"), property), "const").as_str()
}

/// The constant field that every alternative holds, when the alternatives are tagged objects.
fn tag(alternatives: &[Value]) -> Option<&str> {
    let first = at(alternatives.first()?, "properties").as_object()?;
    first.keys().map(String::as_str).find(|field| {
        alternatives
            .iter()
            .all(|one| constant(one, field).is_some())
    })
}

impl<'a> Definitions<'a> {
    /// Names what `requests` and `values` reach. A name that a request type and a value type share,
    /// with different text, goes to the value type, and the request type takes `Input`.
    pub(super) fn named(all: &'a Map<String, Value>, requests: &[&str], values: &[&str]) -> Result<Self, String> {
        let asked = reached(all, requests)?;
        let answered = reached(all, values)?;
        let names = asked
            .union(&answered)
            .map(|name| (name.clone(), base(name).to_owned()))
            .collect();
        let mut definitions = Self { all, names };
        loop {
            let renamed: Vec<String> = definitions
                .clashing()?
                .into_iter()
                .filter(|name| !answered.contains(name))
                .collect();
            if renamed.is_empty() {
                break;
            }
            for name in renamed {
                definitions
                    .names
                    .entry(name)
                    .and_modify(|held| held.push_str("Input"));
            }
        }
        definitions.refused_names()?;
        Ok(definitions)
    }

    /// Every definition whose name another one takes with other text.
    fn clashing(&self) -> Result<BTreeSet<String>, String> {
        let mut texts: BTreeMap<&str, BTreeMap<String, Vec<&String>>> = BTreeMap::new();
        for (definition, name) in &self.names {
            let text = self.block(definition)?;
            texts
                .entry(name)
                .or_default()
                .entry(text)
                .or_default()
                .push(definition);
        }
        Ok(texts
            .into_values()
            .filter(|alike| alike.len() > 1)
            .flat_map(BTreeMap::into_values)
            .flatten()
            .cloned()
            .collect())
    }

    fn refused_names(&self) -> Result<(), String> {
        let taken = self
            .names
            .values()
            .find(|name| TAKEN.contains(&name.as_str()));
        match (taken, self.clashing()?.into_iter().next()) {
            (Some(name), _) => Err(format!("python: a definition takes the name {name}")),
            (None, Some(name)) => Err(format!("python: two value types share the name of {name}")),
            (None, None) => Ok(()),
        }
    }

    pub(super) fn name(&self, definition: &str) -> Result<String, String> {
        let definition = terminal(self.all, definition)?;
        self.names
            .get(&definition)
            .cloned()
            .ok_or_else(|| format!("python: {definition} was not named"))
    }

    /// The fields of an object definition.
    pub(super) fn fields(&self, definition: &str) -> Result<Vec<Field>, String> {
        let definition = terminal(self.all, definition)?;
        let name = self.name(&definition)?;
        let node = shape(defined(self.all, &definition)?);
        self.fields_of(&name, node, &mut String::new())
    }

    /// The text of every type, one of each name.
    pub(super) fn render(&self) -> Result<String, String> {
        let mut blocks = BTreeMap::new();
        for (definition, name) in &self.names {
            blocks.insert(name, self.block(definition)?);
        }
        Ok(blocks.into_values().collect())
    }

    /// The text that one definition adds: its classes, or its alias.
    fn block(&self, definition: &str) -> Result<String, String> {
        let node = defined(self.all, definition)?;
        let name = &self.name(definition)?;
        let shaped = shape(node);
        let mut before = String::new();
        let own = match at(shaped, "anyOf").as_array() {
            Some(alternatives) if tag(alternatives).is_some() => self.tagged(name, alternatives, &mut before)?,
            _ if at(shaped, "properties").is_object() => return self.dataclass(name, shaped, &docstring(node)),
            _ => format!(
                "\n\n{name} = {}\n",
                self.expression(name, shaped, &mut before)?
            ),
        };
        before.push_str(&own);
        Ok(before)
    }

    fn tagged(&self, name: &str, alternatives: &[Value], before: &mut String) -> Result<String, String> {
        let field = tag(alternatives).ok_or("python: alternatives without a tag")?;
        let mut members = Vec::new();
        for alternative in alternatives {
            let value = constant(alternative, field).ok_or("python: an alternative without its tag")?;
            let member = format!("{name}{}", camel(value));
            before.push_str(&self.dataclass(&member, alternative, &docstring(alternative))?);
            members.push(format!("\"{member}\""));
        }
        Ok(format!(
            "\n\n{name} = typing.Union[{}]\n",
            members.join(", ")
        ))
    }

    fn dataclass(&self, name: &str, node: &Value, doc: &str) -> Result<String, String> {
        let mut before = String::new();
        let fields = self.fields_of(name, node, &mut before)?;
        let wire: Vec<String> = fields
            .iter()
            .filter(|field| field.name != field.wire)
            .map(|field| format!("\"{}\": \"{}\"", field.name, field.wire))
            .collect();
        let mut text = format!("{before}\n\n@dataclasses.dataclass(frozen=True, kw_only=True)\nclass {name}:\n{doc}");
        if !wire.is_empty() {
            let _ = writeln!(
                text,
                "    _WIRE: typing.ClassVar[dict] = {{{}}}",
                wire.join(", ")
            );
        }
        for field in &fields {
            let _ = writeln!(text, "    {}", field.declaration());
        }
        if fields.is_empty() && doc.is_empty() {
            text.push_str("    pass\n");
        }
        Ok(text)
    }

    fn fields_of(&self, class: &str, node: &Value, before: &mut String) -> Result<Vec<Field>, String> {
        let required: BTreeSet<&str> = at(node, "required")
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let mut fields = at(node, "properties")
            .as_object()
            .into_iter()
            .flatten()
            .map(|(wire, property)| {
                let inline = format!("{class}{}", camel(wire));
                let annotation = self.expression(&inline, property, before)?;
                Ok(field(
                    wire,
                    property,
                    annotation,
                    required.contains(wire.as_str()),
                ))
            })
            .collect::<Result<Vec<_>, String>>()?;
        // What a caller must give comes first in every class and signature.
        fields.sort_by_key(|field| field.default.is_some());
        Ok(fields)
    }

    /// The type of a node as Python writes it. A named type is quoted, since it may follow. An
    /// object written in place becomes a class of its own, named `inline`, added to `before`.
    fn expression(&self, inline: &str, node: &Value, before: &mut String) -> Result<String, String> {
        let node = shape(node);
        if let Some(reference) = at(node, "$ref").as_str() {
            return Ok(format!("\"{}\"", self.name(last(reference))?));
        }
        let fixed = at(node, "const");
        if fixed.is_string() {
            return Ok(literal(std::slice::from_ref(fixed)));
        }
        if let Some(alternatives) = at(node, "anyOf").as_array() {
            return self.union(inline, alternatives, before);
        }
        self.typed(inline, node, before)
    }

    fn typed(&self, inline: &str, node: &Value, before: &mut String) -> Result<String, String> {
        let kind = at(node, "type").as_str().unwrap_or_default();
        if let Some((_, python)) = PLAIN.iter().find(|(schema, _)| *schema == kind) {
            return Ok((*python).to_owned());
        }
        match kind {
            "array" => Ok(format!(
                "typing.List[{}]",
                self.expression(inline, at(node, "items"), before)?
            )),
            "object" => self.object(inline, node, before),
            _ => Err(format!(
                "python: {inline} has a type that the generator does not write: {node}"
            )),
        }
    }

    fn object(&self, inline: &str, node: &Value, before: &mut String) -> Result<String, String> {
        let extra = at(node, "additionalProperties");
        if extra.is_object() {
            let held = self.expression(inline, extra, before)?;
            return Ok(format!("typing.Dict[str, {held}]"));
        }
        before.push_str(&self.dataclass(inline, node, &docstring(node))?);
        Ok(format!("\"{inline}\""))
    }

    fn union(&self, inline: &str, alternatives: &[Value], before: &mut String) -> Result<String, String> {
        let present: Vec<&Value> = alternatives
            .iter()
            .filter(|one| at(one, "type") != "null")
            .collect();
        let text = self.either(inline, &present, before)?;
        if present.len() < alternatives.len() {
            return Ok(format!("typing.Optional[{text}]"));
        }
        Ok(text)
    }

    /// One of the alternatives: literals when all are constants.
    fn either(&self, inline: &str, present: &[&Value], before: &mut String) -> Result<String, String> {
        if present.iter().all(|one| at(one, "const").is_string()) {
            let constants: Vec<Value> = present.iter().map(|one| at(one, "const").clone()).collect();
            return Ok(literal(&constants));
        }
        let members = present
            .iter()
            .enumerate()
            .map(|(index, one)| self.expression(&format!("{inline}{index}"), one, before))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(match members.as_slice() {
            [one] => one.clone(),
            _ => format!("typing.Union[{}]", members.join(", ")),
        })
    }
}

/// A field that may hold nothing defaults to nothing, so a request type and the answer type of
/// one Rust name render alike.
fn field(wire: &str, property: &Value, annotation: String, required: bool) -> Field {
    let fixed = at(property, "const");
    let constant = fixed.is_string().then(|| fixed.to_string());
    let optional = annotation.starts_with("typing.Optional[");
    let annotation = if required || optional || constant.is_some() {
        annotation
    } else {
        format!("typing.Optional[{annotation}]")
    };
    let default = constant.or_else(|| {
        annotation
            .starts_with("typing.Optional[")
            .then(|| "None".to_owned())
    });
    Field { name: snake(wire), wire: wire.to_owned(), annotation, default }
}
