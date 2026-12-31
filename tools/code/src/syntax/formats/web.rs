use tree_sitter::Node;

use super::{Destination, Document, Format, Item, Kind, Link, ParseFailure, Unread, injections, link, markup, tree};

pub(super) fn html(root: Node<'_>, text: &str) -> Result<Document, ParseFailure> {
    let mut document = Document::default();
    let mut base = None;
    for node in tree::nodes(root) {
        match node.kind() {
            "element" | "script_element" | "style_element" => {
                document.items.extend(element(node, text));
            }
            "attribute" => {
                attribute(node, text, &mut document);
                style_names(node, text, &mut document);
            }
            "start_tag" | "self_closing_tag" if base.is_none() => {
                base = base_href(node, text);
            }
            _ => {}
        }
    }
    for mut injection in injections::html(root, text)? {
        if injection.language == "javascript" {
            injection.language = script_language(root, text, injection.at.start);
        }
        injection.append(text, &mut document);
    }
    if let Some(at) = base {
        document
            .links
            .retain(|link| !matches!(link.target, Destination::Link(_)));
        document
            .unread
            .push(Unread { at, reason: "an HTML base href is not qualified for local link resolution".to_owned() });
    }
    Ok(document)
}

fn base_href(tag: Node<'_>, text: &str) -> Option<std::ops::Range<usize>> {
    let name = tree::child(tag, "tag_name")?;
    if !text[name.byte_range()].eq_ignore_ascii_case("base") {
        return None;
    }
    tag.named_children(&mut tag.walk())
        .filter_map(|attribute| tree::child(attribute, "attribute_name"))
        .map(|name| name.byte_range())
        .find(|at| text[at.clone()].eq_ignore_ascii_case("href"))
}

fn element(node: Node<'_>, text: &str) -> Option<Item> {
    element_at(node.named_child(0)?, node, text)
}

fn element_at(tag: Node<'_>, node: Node<'_>, text: &str) -> Option<Item> {
    let tag = tree::child(tag, "tag_name")?;
    Some(Item::new(
        text[tag.byte_range()].to_ascii_lowercase(),
        tag,
        node,
        Kind::Element,
    ))
}

pub(super) fn inline_tag(source: &str) -> Result<Document, ParseFailure> {
    // Markdown captures a whole tag without its body. Only a complete HTML tag spanning the
    // capture can supply an element or an attribute.
    let tree = tree::parse_tree(source, &Format::HTML.language()).ok_or(ParseFailure::Syntax)?;
    let root = tree.root_node();
    let tag = tree::nodes(root).find(|node| {
        ["start_tag", "self_closing_tag"].contains(&node.kind()) && node.byte_range() == (0..source.len()) && !node.has_error()
    });
    let Some(tag) = tag else {
        return (!root.has_error())
            .then(Document::default)
            .ok_or(ParseFailure::Syntax);
    };
    let mut document = Document::default();
    document.items.extend(element_at(tag, tag, source));
    for node in tag
        .named_children(&mut tag.walk())
        .filter(|node| node.kind() == "attribute")
    {
        attribute(node, source, &mut document);
    }
    Ok(document)
}

/// The class and id names that an attribute uses.
fn style_names(node: Node<'_>, text: &str, document: &mut Document) {
    if let Some((name, value)) = attribute_parts(node).filter(|(_, value)| !value.byte_range().is_empty()) {
        markup::html_attribute(&text[name.byte_range()], value.byte_range(), text, document);
    }
}

fn attribute(node: Node<'_>, text: &str, document: &mut Document) {
    let Some((name, value)) = attribute_parts(node).filter(|(_, value)| !value.byte_range().is_empty()) else {
        return;
    };
    let at = value.byte_range();
    let source = &text[at.clone()];
    let anchor = match text[name.byte_range()].to_ascii_lowercase().as_str() {
        "id" | "name" if anchor_attribute(node, name, source, text) => true,
        "href" | "src" => false,
        _ => return,
    };
    if may_have_character_reference(source) && (anchor || !link::external(source)) {
        document
            .unread
            .push(Unread { at, reason: "the HTML attribute may contain a character reference".to_owned() });
    } else if anchor {
        document
            .items
            .push(Item::new(source.to_owned(), value, node, Kind::Anchor));
    } else {
        document
            .links
            .push(Link { at, target: Destination::Link(source.to_owned()), format: Format::HTML });
    }
}

// Tree-sitter leaves attribute contents raw. A name followed by '=' is literal there.
fn may_have_character_reference(value: &str) -> bool {
    value.split('&').skip(1).any(|tail| {
        let rest = tail.trim_start_matches(|ch: char| ch.is_ascii_alphanumeric());
        tail.starts_with('#') || (rest.len() != tail.len() && !rest.starts_with('='))
    })
}

fn anchor_attribute(node: Node<'_>, name: Node<'_>, source: &str, text: &str) -> bool {
    if text[name.byte_range()].eq_ignore_ascii_case("id") {
        return true;
    }
    let Some(tag) = node.parent() else {
        return false;
    };
    let Some(tag_name) = tree::child(tag, "tag_name") else {
        return false;
    };
    text[tag_name.byte_range()].eq_ignore_ascii_case("a")
        && !tag
            .named_children(&mut tag.walk())
            .filter_map(attribute_parts)
            .any(|(name, value)| text[name.byte_range()].eq_ignore_ascii_case("id") && &text[value.byte_range()] == source)
}

fn attribute_parts(node: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    let name = tree::child(node, "attribute_name")?;
    let value = tree::child(node, "attribute_value").or_else(|| {
        tree::child(
            tree::child(node, "quoted_attribute_value")?,
            "attribute_value",
        )
    })?;
    Some((name, value))
}

fn script_language(root: Node<'_>, text: &str, start: usize) -> String {
    let ty = root
        .named_descendant_for_byte_range(start, start.saturating_add(1))
        .and_then(|node| node.parent())
        .and_then(|script| tree::child(script, "start_tag"))
        .and_then(|tag| {
            tag.named_children(&mut tag.walk())
                .filter_map(attribute_parts)
                .find(|(name, _)| text[name.byte_range()].eq_ignore_ascii_case("type"))
        })
        .map_or("", |(_, value)| text[value.byte_range()].trim());
    match ty.to_ascii_lowercase().as_str() {
        "" | "text/javascript" | "application/javascript" | "module" => "javascript".to_owned(),
        "application/json" | "application/ld+json" => "json".to_owned(),
        _ => ty.to_owned(),
    }
}
