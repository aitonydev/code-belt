use std::ops::Range;
use std::sync::OnceLock;

use tree_sitter::{Node, Query, QueryCursor, StreamingIterator};

use super::{Document, Format, Item, ParseFailure, Unread};

#[derive(Debug)]
pub(super) struct Injection {
    pub at: Range<usize>,
    pub language: String,
}

pub(super) fn html(root: Node<'_>, text: &str) -> Result<Vec<Injection>, ParseFailure> {
    static QUERY: OnceLock<Option<Query>> = OnceLock::new();
    captures(&QUERY, tree_sitter_html::INJECTIONS_QUERY, root, text)
}

pub(super) fn markdown(root: Node<'_>, text: &str) -> Result<Vec<Injection>, ParseFailure> {
    static QUERY: OnceLock<Option<Query>> = OnceLock::new();
    captures(&QUERY, tree_sitter_md::INJECTION_QUERY_BLOCK, root, text)
}

pub(super) fn markdown_inline(root: Node<'_>, text: &str) -> Result<Vec<Injection>, ParseFailure> {
    static QUERY: OnceLock<Option<Query>> = OnceLock::new();
    captures(&QUERY, tree_sitter_md::INJECTION_QUERY_INLINE, root, text)
}

fn captures(
    cache: &OnceLock<Option<Query>>,
    pattern: &str,
    root: Node<'_>,
    text: &str,
) -> Result<Vec<Injection>, ParseFailure> {
    let query = cache
        .get_or_init(|| Query::new(&root.language(), pattern).ok())
        .as_ref()
        .ok_or(ParseFailure::Syntax)?;
    let content = query
        .capture_index_for_name("injection.content")
        .ok_or(ParseFailure::Syntax)?;
    let language = query.capture_index_for_name("injection.language");
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, root, text.as_bytes());
    let mut found = Vec::new();
    while let Some(matched) = matches.next() {
        let captured = matched
            .captures()
            .iter()
            .find(|capture| Some(capture.index) == language);
        let language = captured
            .map(|capture| &text[capture.node.byte_range()])
            .or_else(|| {
                query
                    .property_settings(matched.pattern_index)
                    .iter()
                    .find(|setting| setting.key.as_ref() == "injection.language")?
                    .value
                    .as_deref()
            })
            .ok_or(ParseFailure::Syntax)?;
        found.extend(
            matched
                .nodes_for_capture_index(content)
                .map(|node| Injection { at: node.byte_range(), language: language.to_owned() }),
        );
    }
    Ok(found)
}

impl Injection {
    pub(super) fn append(self, text: &str, document: &mut Document) {
        let source = &text[self.at.clone()];
        let language = self.language.to_ascii_lowercase();
        let parsed = if super::language::of_extension(&language) == Some(code_contract::LanguageName::Bash) {
            shell(source).ok().map(Ok)
        } else {
            super::code_blocks::read_labelled(source, &language, &self.language).or_else(|| {
                Format::from_extension(&language)
                    .filter(|format| *format != Format::MARKDOWN)
                    .map(|format| format.read(source))
            })
        };
        if let Some(parsed) = parsed {
            self.append_result(parsed, document);
        } else {
            document
                .unparsed_injections
                .push(super::InjectionGap { at: self.at, language: self.language });
        }
    }

    pub(super) fn append_result(self, parsed: Result<Document, ParseFailure>, document: &mut Document) {
        match parsed {
            Ok(embedded) => document.append_at(embedded, self.at.start),
            Err(_) => document.unread.push(Unread {
                at: self.at,
                reason: format!(
                    "Code Belt could not parse the embedded {} source",
                    self.language
                ),
            }),
        }
    }
}

fn shell(source: &str) -> Result<Document, ParseFailure> {
    let outline = crate::syntax::bash::outline(source).ok_or(ParseFailure::Syntax)?;
    let items = outline
        .items
        .into_iter()
        .map(|item| Item {
            name: item.name,
            kind: item.kind,
            at: item.start..item.end,
            extent: item.node.0..item.node.1,
            members: Vec::new(),
        })
        .collect();
    Ok(Document { items, ..Document::default() })
}
