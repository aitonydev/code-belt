use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::{Destination, Document, Format, Item, Kind, Link, ParseFailure, Unread, injections, link, tree, web};

pub(super) fn read(root: Node<'_>, text: &str) -> Result<Document, ParseFailure> {
    let mut document = Document { unread: misread(root), ..Document::default() };
    let mut anchors = Anchors::default();
    for node in tree::nodes(root).filter(|node| matches!(node.kind(), "atx_heading" | "setext_heading")) {
        document.items.extend(heading(node, text, &mut anchors)?);
    }
    let definitions = definitions(root, text, &mut document);
    for injection in injections::markdown(root, text)? {
        if injection.language == "markdown_inline" {
            let inline = inline(&text[injection.at.clone()], &definitions);
            injection.append_result(inline, &mut document);
        } else {
            injection.append(text, &mut document);
        }
    }
    Ok(document)
}

/// The blocks that the grammar misreads. Any text is Markdown, so a fault in the tree is one of the grammar
/// and leaves the rest of the file read.
fn misread(root: Node<'_>) -> Vec<Unread> {
    tree::nodes(root)
        .filter(|node| node.is_error() || node.is_missing())
        .map(|node| Unread {
            at: node.parent().unwrap_or(node).byte_range(),
            reason: "the Markdown grammar could not read this block".to_owned(),
        })
        .collect()
}

fn definitions(root: Node<'_>, text: &str, document: &mut Document) -> HashMap<String, Option<Destination>> {
    let mut definitions = HashMap::new();
    for (label, link) in tree::nodes(root)
        .filter(|node| node.kind() == "link_reference_definition")
        .filter_map(|node| reference_definition(node, text))
    {
        let target = match link {
            Ok(link) => {
                let target = link.target.clone();
                document.links.push(link);
                Some(target)
            }
            Err(unread) => {
                document.unread.push(unread);
                None
            }
        };
        definitions.entry(label).or_insert(target);
    }
    definitions
}

fn heading(node: Node<'_>, text: &str, anchors: &mut Anchors) -> Result<Option<Item>, ParseFailure> {
    let Some(content) = node.child_by_field_name("heading_content") else {
        return Ok(None);
    };
    let content = tree::child(content, "inline").unwrap_or(content);
    let source = &text[content.byte_range()];
    let inline = tree::parse(source, &tree_sitter_md::INLINE_LANGUAGE.into()).ok_or(ParseFailure::Syntax)?;
    let mut rendered = String::new();
    let mut after = 0;
    for node in tree::nodes(inline.root_node()).filter(|node| {
        matches!(
            node.kind(),
            "link_label" | "link_destination" | "link_title" | "html_tag"
        )
    }) {
        if let Some(before) = source.get(after..node.start_byte()) {
            rendered.push_str(before);
            after = node.end_byte();
        }
    }
    rendered.push_str(&source[after..]);
    let slug = rendered
        .trim()
        .chars()
        .flat_map(char::to_lowercase)
        .filter_map(|ch| {
            if ch.is_whitespace() {
                Some('-')
            } else if ch.is_alphanumeric() || matches!(ch, '-' | '_') {
                Some(ch)
            } else {
                None
            }
        })
        .collect::<String>();
    if slug.is_empty() {
        return Ok(None);
    }
    let id = anchors.next(slug).ok_or(ParseFailure::Syntax)?;
    Ok(Some(Item::new(id, content, node, Kind::Heading)))
}

#[derive(Default)]
struct Anchors {
    used: HashSet<String>,
    suffix: HashMap<String, usize>,
}

impl Anchors {
    fn next(&mut self, slug: String) -> Option<String> {
        if self.used.insert(slug.clone()) {
            return Some(slug);
        }
        let next = self.suffix.entry(slug.clone()).or_insert(1);
        let (suffix, id) = (*next..=self.used.len())
            .map(|suffix| (suffix, format!("{slug}-{suffix}")))
            .find(|(_, candidate)| self.used.insert(candidate.clone()))?;
        *next = suffix + 1;
        Some(id)
    }
}

fn reference_definition(node: Node<'_>, text: &str) -> Option<(String, Result<Link, Unread>)> {
    let label = tree::child(node, "link_label")?;
    let link = destination(tree::child(node, "link_destination")?, text)?;
    Some((label_key(&text[label.byte_range()]), link))
}

fn label_key(text: &str) -> String {
    text.trim_start_matches('[')
        .trim_end_matches(']')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn inline(text: &str, definitions: &HashMap<String, Option<Destination>>) -> Result<Document, ParseFailure> {
    let tree = tree::parse(text, &tree_sitter_md::INLINE_LANGUAGE.into()).ok_or(ParseFailure::Syntax)?;
    let mut unread = Vec::new();
    let links = tree::nodes(tree.root_node())
        .filter_map(|node| match node.kind() {
            "link_destination" | "uri_autolink" => match destination(node, text)? {
                Ok(link) => Some(link),
                Err(gap) => {
                    unread.push(gap);
                    None
                }
            },
            "full_reference_link" | "collapsed_reference_link" | "shortcut_link" | "image"
                if tree::child(node, "link_destination").is_none() =>
            {
                let label = ["link_label", "link_text", "image_description"]
                    .into_iter()
                    .find_map(|kind| tree::child(node, kind))?;
                let Some(target) = definitions.get(&label_key(&text[label.byte_range()])) else {
                    if matches!(
                        node.kind(),
                        "full_reference_link" | "collapsed_reference_link"
                    ) {
                        unread.push(Unread {
                            at: label.byte_range(),
                            reason: "the Markdown reference label has no definition".to_owned(),
                        });
                    }
                    return None;
                };
                Some(Link { at: node.byte_range(), target: target.clone()?, format: Format::MARKDOWN })
            }
            _ => None,
        })
        .collect();
    let mut document = Document { links, unread, ..Document::default() };
    for injection in injections::markdown_inline(tree.root_node(), text)? {
        let source = &text[injection.at.clone()];
        match injection.language.as_str() {
            "html" if source.starts_with("</") => {}
            "html" => injection.append_result(web::inline_tag(source), &mut document),
            _ => injection.append(text, &mut document),
        }
    }
    Ok(document)
}

fn destination(node: Node<'_>, text: &str) -> Option<Result<Link, Unread>> {
    let at = node.byte_range();
    let at = text[at.clone()]
        .strip_prefix('<')
        .and_then(|value| value.strip_suffix('>'))
        .map_or_else(|| at.clone(), |_| at.start + 1..at.end - 1);
    let value = unescaped(node, text, at.clone());
    if !link::external(&value)
        && node.named_children(&mut node.walk()).any(|child| {
            matches!(
                child.kind(),
                "entity_reference" | "numeric_character_reference"
            )
        })
    {
        return Some(Err(Unread {
            at,
            reason: "the Markdown link contains a character reference".to_owned(),
        }));
    }
    (!value.is_empty()).then_some(Ok(Link {
        at,
        target: Destination::Link(value),
        format: Format::MARKDOWN,
    }))
}

fn unescaped(node: Node<'_>, text: &str, at: std::ops::Range<usize>) -> String {
    let mut value = String::new();
    let mut after = at.start;
    for escaped in tree::nodes(node).filter(|part| part.kind() == "backslash_escape") {
        value.push_str(&text[after..escaped.start_byte()]);
        value.push_str(&text[escaped.start_byte() + 1..escaped.end_byte()]);
        after = escaped.end_byte();
    }
    value.push_str(&text[after..at.end]);
    value
}
