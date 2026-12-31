//! The keys of a JSON or YAML document, read from the syntax of the document.

use std::collections::HashSet;

use tree_sitter::Node;

use super::{Document, Format, Item, Kind, ParseFailure, Unread, tree};

#[derive(Clone, Copy, Debug)]
pub(super) struct MappingReader {
    decode: fn(&str) -> Option<String>,
    json: bool,
}

impl MappingReader {
    pub(super) const JSON: Self = Self { decode: |source| serde_json::from_str(source).ok(), json: true };
    pub(super) const YAML: Self = Self { decode: |source| serde_saphyr::from_str(source).ok(), json: false };
}

pub(super) fn read(format: Format, root: Node<'_>, text: &str) -> Result<Document, ParseFailure> {
    let Some(reader) = format.0.mapping else {
        return Err(ParseFailure::Syntax);
    };
    if reader.json {
        serde_json::from_str::<serde::de::IgnoredAny>(text).map_err(|_| ParseFailure::Syntax)?;
    }
    let pairs = tree::nodes(root)
        .filter(|node| matches!(node.kind(), "pair" | "block_mapping_pair" | "flow_pair"))
        .filter_map(|pair| pair.child_by_field_name("key").map(|key| (pair, key)));
    let mut document = Document::default();
    let mut seen = HashSet::new();
    for (pair, key) in pairs {
        let source = &text[key.byte_range()];
        let name = (reader.decode)(source).ok_or(ParseFailure::Syntax)?;
        if reader.json && !seen.insert((pair.parent(), name.clone())) {
            document
                .unread
                .push(Unread { at: key.byte_range(), reason: "a JSON object repeats this key".to_owned() });
        }
        document.items.push(Item::new(name, key, pair, Kind::Key));
    }
    Ok(document)
}
