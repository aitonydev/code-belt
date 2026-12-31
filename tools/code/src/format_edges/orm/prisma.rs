//! The tables that a Prisma schema declares: each `model`, under the name its `@@map` gives, else
//! under its own name, in the schema its `@@schema` names. Prisma's own tool prints the names of a
//! schema's tables and never where they are written, so this reads the place from the lines of the
//! file; a model that its first line does not open (`model A { id Int }`) is left to the tool's list.

use std::ops::Range;

/// A table of a model, and where its name is written: the `@@map` string, else the model's name.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Declared {
    pub name: String,
    pub schema: Option<String>,
    pub at: Range<usize>,
}

/// A model that has been opened and not yet closed.
struct Open {
    model: Declared,
    mapped: bool,
}

pub(super) fn tables(text: &str) -> Vec<Declared> {
    let mut found = Vec::new();
    let mut open: Option<Open> = None;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let code = line.split("//").next().unwrap_or(line);
        open = match open.take() {
            None => opened(code, start),
            Some(model) if code.trim() == "}" => {
                found.push(model.model);
                None
            }
            Some(model) => Some(attributed(model, code, start)),
        };
        start += line.len();
    }
    found
}

/// The model that the line opens: `model User {`.
fn opened(code: &str, start: usize) -> Option<Open> {
    let rest = code.trim_start().strip_prefix("model")?;
    let name = rest.strip_prefix(char::is_whitespace)?.trim_start();
    let word = name
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next()
        .filter(|word| !word.is_empty())?;
    name[word.len()..].trim_start().starts_with('{').then(|| {
        let from = start + (code.len() - name.len());
        Open { model: Declared { name: word.to_owned(), schema: None, at: from..from + word.len() }, mapped: false }
    })
}

/// The model, with the table name or the schema that an attribute of the line sets.
fn attributed(mut open: Open, code: &str, start: usize) -> Open {
    if let Some((value, at)) = string_after(code, "@@map(") {
        value.clone_into(&mut open.model.name);
        open.model.at = start + at.start..start + at.end;
        open.mapped = true;
    }
    if let Some((value, _)) = string_after(code, "@@schema(") {
        open.model.schema = Some(value.to_owned());
    }
    open
}

/// The string after `attribute` and its quote: its text, and its place in the line with the quotes.
fn string_after<'t>(code: &'t str, attribute: &str) -> Option<(&'t str, Range<usize>)> {
    let from = code.find(attribute)? + attribute.len();
    let rest = code[from..].trim_start();
    let begin = code.len() - rest.len();
    let inner = rest.strip_prefix('"')?;
    let value = inner.split('"').next()?;
    Some((value, begin..begin + value.len() + 2))
}

#[cfg(test)]
mod tests {
    use super::{Declared, tables};

    fn read(text: &str) -> Vec<(String, Option<String>, String)> {
        tables(text)
            .into_iter()
            .map(|Declared { name, schema, at }| (name, schema, text[at].to_owned()))
            .collect()
    }

    #[test]
    fn a_model_is_a_table_under_its_name_and_a_map_renames_it_at_the_mapped_string() {
        let text = "model Note {\n  id Int @id\n}\n\nmodel User {\n  id Int\n  @@map(\"users\")\n}\n";
        assert_eq!(
            read(text),
            [
                ("Note".into(), None, "Note".into()),
                ("users".into(), None, "\"users\"".into())
            ]
        );
    }

    #[test]
    fn a_schema_attribute_puts_the_table_in_that_schema() {
        let text = "model T {\n  @@schema(\"auth\")\n  @@map(\"t_x\")\n}\n";
        assert_eq!(
            read(text),
            [("t_x".into(), Some("auth".into()), "\"t_x\"".into())]
        );
    }

    #[test]
    fn an_enum_a_view_a_comment_and_a_field_named_model_declare_no_table() {
        let text = "// model Hidden {\nenum Role {\n  A\n}\nview V {\n  id Int\n}\nmodel Real {\n  model String\n  @@index([model]) // @@map(\"no\")\n}\ntype model_x {\n}\n";
        assert_eq!(read(text), [("Real".into(), None, "Real".into())]);
    }

    #[test]
    fn a_model_with_a_map_after_other_attributes_and_crlf_line_ends_is_read_at_its_bytes() {
        let text = "model A {\r\n  id Int\r\n  @@unique([id])\r\n  @@map(\"a_t\")\r\n}\r\n";
        assert_eq!(read(text), [("a_t".into(), None, "\"a_t\"".into())]);
    }

    #[test]
    fn a_model_that_never_closes_is_not_a_table() {
        assert_eq!(read("model A {\n  id Int\n"), []);
    }
}
