use oxc::span::Span;

use super::{Item, Reader, Shape, byte, head, mark_exported};

impl Reader<'_> {
    pub(super) fn item(&self, name: &str, span: Span, shape: Shape, mut members: Vec<Item>) -> Item {
        if shape.exported {
            members.iter_mut().for_each(mark_exported);
        }
        Item {
            name: name.to_owned(),
            start: byte(span.start),
            end: byte(span.end),
            kind: shape.kind,
            exported: shape.exported,
            head: head(self.text, shape.node, shape.body),
            detail: None,
            node: (byte(shape.node.start), byte(shape.node.end)),
            members,
            tags: Vec::new(),
            sources: None,
        }
    }

    /// The text of a module name as the statement spells it, without its quotes.
    pub(super) fn module(&self, literal: Span) -> &str {
        self.slice(literal.start, literal.end)
            .trim_matches(['\'', '"', '`'])
    }

    pub(super) fn slice(&self, start: u32, end: u32) -> &str {
        self.text.get(byte(start)..byte(end)).unwrap_or_default()
    }
}
