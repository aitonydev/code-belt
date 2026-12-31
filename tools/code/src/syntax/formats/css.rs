//! The CSS reader: the names that a stylesheet declares (custom properties, classes, ids,
//! keyframes and Tailwind `@theme` tokens) and the places where it uses them. A statement that the
//! grammar cannot read, such as the Tailwind v4 `@custom-variant` or `@plugin`, becomes an unread
//! region of the file; the rest of the file is still read.

use std::iter::Peekable;
use std::ops::Range;
use std::str::Chars;

use tree_sitter::Node;

use super::{Destination, Document, Format, Item, Kind, Link, ParseFailure, StyleName, Unread, tree};

/// The most statements of one file that the grammar may refuse before the file is called unread.
const ROUNDS: usize = 64;

pub(super) fn read(format: Format, text: &str) -> Result<Document, ParseFailure> {
    let (source, unread) = readable(format, text)?;
    let syntax = format.tolerant_syntax(&source)?;
    let mut document = Document { unread, ..Document::default() };
    for node in tree::nodes(syntax.root_node()) {
        read_node(node, &source, &mut document);
    }
    Ok(document)
}

/// What a node of a stylesheet declares, by the kind of the node.
type Declare = fn(Node<'_>, &str) -> Option<Item>;

const DECLARERS: [(&str, Declare); 4] = [
    ("rule_set", selector),
    ("class_name", |node, text| {
        name(node, text, Kind::Class, "class_selector")
    }),
    ("id_name", |node, text| {
        name(node, text, Kind::Id, "id_selector")
    }),
    ("keyframes_statement", keyframes),
];

fn read_node(node: Node<'_>, text: &str, document: &mut Document) {
    match node.kind() {
        "call_expression" => document.links.extend(link(node, text)),
        "declaration" => {
            document.items.extend(custom_property(node, text));
            document.links.extend(animation(node, text));
            document.links.extend(composes(node, text));
        }
        "import_statement" => import(node, text, document),
        "at_rule" | "postcss_statement" => {
            document.items.extend(at_rule(node, text));
            document.links.extend(apply(node, text));
        }
        kind => document.items.extend(
            DECLARERS
                .iter()
                .find(|(declared, _)| *declared == kind)
                .and_then(|(_, declare)| declare(node, text)),
        ),
    }
}

/// The text with each statement that the grammar misreads blanked to spaces, so that the rest
/// parses, and the unread region that each blanked statement leaves.
pub(super) fn readable(format: Format, text: &str) -> Result<(String, Vec<Unread>), ParseFailure> {
    let mut source = text.to_owned();
    let mut unread = Vec::new();
    for _ in 0..ROUNDS {
        let syntax = format.tolerant_syntax(&source)?;
        let faults = faults(syntax.root_node());
        if faults.is_empty() {
            return Ok((source, unread));
        }
        let blanked = statements(&source, &faults);
        let program = format.origin().program;
        let reason = format!(
            "{} {} does not read this CSS statement",
            program.name, program.version
        );
        let before = source.clone();
        let lost: Vec<Range<usize>> = blanked
            .into_iter()
            .filter_map(|at| settle(&mut source, at))
            .collect();
        if source == before {
            return Err(ParseFailure::Syntax);
        }
        unread.extend(
            lost.into_iter()
                .map(|at| Unread { at: trimmed(text, at), reason: reason.clone() }),
        );
    }
    Err(ParseFailure::Syntax)
}

/// Repairs the part of a misread statement that can be, or blanks the statement. The range that
/// is left unread, if any.
fn settle(source: &mut String, statement: Range<usize>) -> Option<Range<usize>> {
    let Repair { at, with, unread } =
        repair(source, &statement).unwrap_or_else(|| Repair { with: " ".repeat(statement.len()), at: statement, unread: true });
    source.replace_range(at.clone(), &with);
    unread.then_some(at)
}

/// The text that stands in place of part of a misread statement, so that the rest parses, and
/// whether the part is then unread.
struct Repair {
    at: Range<usize>,
    with: String,
    unread: bool,
}

/// The one part of a misread statement whose replacement by text of the same length lets the rest
/// of it parse: the condition of a `@media` or `@container` rule becomes `all`, which the grammar
/// reads, and the fractional percentage of a keyframe step (`12.5%`) is cut to its whole part.
fn repair(source: &str, statement: &Range<usize>) -> Option<Repair> {
    let written = &source[statement.clone()];
    let start = statement.start + (written.len() - written.trim_start().len());
    let opening = start + source[start..statement.end].find('{')?;
    let head = &source[start..opening];
    let lower = head.to_ascii_lowercase();
    let condition = ["@media", "@container"]
        .iter()
        .find(|keyword| lower.starts_with(**keyword))
        .map(|keyword| start + keyword.len()..opening);
    match condition {
        Some(at) if source[at.clone()].trim() != "all" && at.len() > 3 => {
            Some(Repair { with: format!(" all{}", " ".repeat(at.len() - 4)), at, unread: true })
        }
        Some(_) => None,
        None => whole_percentages(head)
            .map(|with| Repair { at: start..opening, with, unread: false })
            .or_else(|| nested_selector(head, start..opening)),
    }
}

/// A nested rule whose selector the grammar misreads, such as `[aria-busy] &:disabled`: its block is
/// read under the selector `&`, and the selector is unread.
fn nested_selector(head: &str, at: Range<usize>) -> Option<Repair> {
    let selector = head.trim();
    (!selector.starts_with('@') && selector != "&" && head.len() > 1).then(|| Repair {
        with: format!("&{}", " ".repeat(head.len() - 1)),
        at,
        unread: true,
    })
}

/// `12.5%, 37.5%` as `12%, 37%` and spaces, when every part of `head` is a percentage.
fn whole_percentages(head: &str) -> Option<String> {
    let parts: Vec<&str> = head.split(',').map(str::trim).collect();
    let fractional = parts.iter().any(|part| part.contains('.'));
    let steps = parts.iter().all(|part| {
        part.strip_suffix('%')
            .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit() || c == '.'))
    });
    (fractional && steps).then(|| {
        let whole = parts
            .iter()
            .map(|part| {
                format!(
                    "{}%",
                    part.split('.')
                        .next()
                        .unwrap_or_default()
                        .trim_end_matches('%')
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{whole:<width$}", width = head.len())
    })
}

/// Where the grammar gave up: the start of each error node and the place of each missing token,
/// which `tree::nodes` skips because it is not a named node.
fn faults(root: Node<'_>) -> Vec<usize> {
    fn collect(node: Node<'_>, found: &mut Vec<usize>) {
        if node.is_error() {
            found.push(node.start_byte());
            return;
        }
        if node.is_missing() {
            // The token is absent, so the statement it belongs to starts at its parent.
            found.push(
                node.parent()
                    .map_or_else(|| node.start_byte(), |parent| parent.start_byte()),
            );
            return;
        }
        for child in node.children(&mut node.walk()).filter(Node::has_error) {
            collect(child, found);
        }
    }
    let mut found = Vec::new();
    if root.has_error() {
        collect(root, &mut found);
    }
    found
}

fn trimmed(text: &str, at: Range<usize>) -> Range<usize> {
    let held = &text[at.clone()];
    at.start + (held.len() - held.trim_start().len())..at.start + held.trim_end().len()
}

/// The statements that hold the faults, each once, and none already blank.
fn statements(source: &str, faults: &[usize]) -> Vec<Range<usize>> {
    let structure = structure(source.as_bytes());
    let mut found: Vec<Range<usize>> = faults
        .iter()
        .map(|at| statement(&structure, *at, source.len()))
        .filter(|at| !source[at.clone()].trim().is_empty())
        .collect();
    found.sort_by_key(|at| at.start);
    found.dedup();
    let mut merged: Vec<Range<usize>> = Vec::new();
    for at in found {
        match merged.last_mut() {
            Some(last) if at.start < last.end => last.end = last.end.max(at.end),
            _ => merged.push(at),
        }
    }
    merged
}

/// The statement that holds `at`: after the structural byte before it, up to its own end.
fn statement(structure: &[(usize, u8)], at: usize, len: usize) -> Range<usize> {
    let before = structure.partition_point(|(place, _)| *place < at);
    let start = before
        .checked_sub(1)
        .and_then(|last| structure.get(last))
        .map_or(0, |(place, _)| place + 1);
    let end = match structure.get(before..).and_then(<[_]>::split_first) {
        None => len,
        Some(((place, b';'), _)) => place + 1,
        Some(((place, b'}'), _)) => *place,
        Some((_, rest)) => closing(rest).map_or(len, |place| place + 1),
    };
    start..end.max(start)
}

/// The place of the `}` that closes the `{` that came just before `structure`.
fn closing(structure: &[(usize, u8)]) -> Option<usize> {
    let mut depth = 1_usize;
    for (place, byte) in structure {
        match byte {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(*place);
        }
    }
    None
}

/// The `;`, `{` and `}` that are structure: not in a comment, a string or a parenthesis.
fn structure(bytes: &[u8]) -> Vec<(usize, u8)> {
    let mut found = Vec::new();
    let mut parentheses = 0_usize;
    let mut at = 0;
    while let Some(byte) = bytes.get(at).copied() {
        if let Some(end) = skipped(bytes, at) {
            at = end + 1;
            continue;
        }
        if is_structure(byte, &mut parentheses) {
            found.push((at, byte));
        }
        at += 1;
    }
    found
}

/// Tracks the depth of parentheses, and says whether `byte` is structure at that depth.
const fn is_structure(byte: u8, parentheses: &mut usize) -> bool {
    match byte {
        b'(' => {
            *parentheses += 1;
            false
        }
        b')' => {
            *parentheses = parentheses.saturating_sub(1);
            false
        }
        b';' | b'{' | b'}' => *parentheses == 0,
        _ => false,
    }
}

/// The index of the last byte of the comment, string or escape that starts at `at`.
fn skipped(bytes: &[u8], at: usize) -> Option<usize> {
    match (bytes.get(at)?, bytes.get(at + 1)) {
        (b'/', Some(b'*')) => Some(comment_end(bytes, at)),
        (quote @ (b'"' | b'\''), _) => Some(string_end(bytes, at, *quote)),
        (b'\\', _) => Some(at + 1),
        _ => None,
    }
}

/// The index of the last byte of the comment that starts at `at`.
fn comment_end(bytes: &[u8], at: usize) -> usize {
    bytes
        .get(at + 2..)
        .and_then(|rest| rest.windows(2).position(|pair| pair == b"*/"))
        .map_or(bytes.len(), |end| at + 2 + end + 1)
}

/// The index of the closing quote of the string that starts at `at`, or of the end of its line.
fn string_end(bytes: &[u8], at: usize, quote: u8) -> usize {
    let mut end = at + 1;
    while let Some(byte) = bytes
        .get(end)
        .filter(|byte| **byte != quote && **byte != b'\n')
    {
        end += if *byte == b'\\' { 2 } else { 1 };
    }
    end
}

fn import(node: Node<'_>, text: &str, document: &mut Document) {
    let Some(path) = node
        .named_children(&mut node.walk())
        .find(|child| child.kind() != "comment")
        .filter(|child| child.kind() == "string_value")
    else {
        return;
    };
    let Some(at) = argument(path) else {
        return;
    };
    let value = &text[at.clone()];
    if value.contains('\\') {
        document
            .unread
            .push(Unread { at, reason: "an escaped CSS import path is not read".to_owned() });
        return;
    }
    document
        .links
        .push(Link { at, target: Destination::Link(value.to_owned()), format: Format::CSS });
}

fn custom_property(node: Node<'_>, text: &str) -> Option<Item> {
    let property = tree::child(node, "property_name")?;
    text[property.byte_range()].starts_with("--").then(|| {
        Item::new(
            text[property.byte_range()].to_owned(),
            property,
            node,
            Kind::CustomProperty,
        )
    })
}

/// The keyframes that `animation` and `animation-name` name, and that a custom property holds for
/// a later `animation: var(--animate-wiggle)`: one named for animation (Tailwind's `--animate-*`)
/// or valued with a duration. Every word of the value that can be a name is one: a keyword such as
/// `ease` names keyframes only where a rule of that name exists.
fn animation(node: Node<'_>, text: &str) -> Vec<Link> {
    let Some(property) = tree::child(node, "property_name").map(|name| text[name.byte_range()].to_ascii_lowercase()) else {
        return Vec::new();
    };
    if !(matches!(property.as_str(), "animation" | "animation-name") || holds_animation(node, text, &property)) {
        return Vec::new();
    }
    node.named_children(&mut node.walk())
        .filter(|value| value.kind() == "plain_value")
        .map(|value| Link {
            at: value.byte_range(),
            target: Destination::StyleName(StyleName::Keyframes, unescaped(&text[value.byte_range()])),
            format: Format::CSS,
        })
        .collect()
}

/// The classes that a CSS module's `composes: a b from "./other.css"` takes in: each word before
/// `from`.
fn composes(node: Node<'_>, text: &str) -> Vec<Link> {
    let is_composes =
        tree::child(node, "property_name").is_some_and(|name| text[name.byte_range()].eq_ignore_ascii_case("composes"));
    if !is_composes {
        return Vec::new();
    }
    node.named_children(&mut node.walk())
        .filter(|word| word.kind() == "plain_value")
        .take_while(|word| &text[word.byte_range()] != "from")
        .map(|word| Link {
            at: word.byte_range(),
            target: Destination::StyleName(StyleName::Class, text[word.byte_range()].to_owned()),
            format: Format::CSS,
        })
        .collect()
}

/// Whether a custom property is named for animation or holds a duration, as `viaVar 1s` does.
fn holds_animation(node: Node<'_>, text: &str, property: &str) -> bool {
    property.starts_with("--")
        && (property.contains("anim")
            || node.named_children(&mut node.walk()).any(|value| {
                matches!(value.kind(), "integer_value" | "float_value")
                    && matches!(
                        text[value.byte_range()].trim_start_matches(|c: char| c.is_ascii_digit() || c == '.'),
                        "s" | "ms"
                    )
            }))
}

/// The classes that `@apply` names: each word, without its variants and its `!`. Tailwind v4
/// applies only utilities, but `PostCSS` and Tailwind v3 apply any class of the stylesheets.
fn apply(node: Node<'_>, text: &str) -> Vec<Link> {
    let is_apply =
        tree::child(node, "at_keyword").is_some_and(|keyword| text[keyword.byte_range()].eq_ignore_ascii_case("@apply"));
    if !is_apply {
        return Vec::new();
    }
    node.named_children(&mut node.walk())
        .filter(|word| {
            matches!(
                word.kind(),
                "plain_value" | "important_value" | "keyword_query"
            )
        })
        .map(|word| {
            let name = text[word.byte_range()]
                .rsplit(':')
                .next()
                .unwrap_or_default();
            Link {
                at: word.byte_range(),
                target: Destination::StyleName(StyleName::Class, name.trim_matches('!').to_owned()),
                format: Format::CSS,
            }
        })
        .collect()
}

fn selector(node: Node<'_>, text: &str) -> Option<Item> {
    let selectors = tree::child(node, "selectors")?;
    Some(Item::new(
        text[selectors.byte_range()].to_owned(),
        selectors,
        node,
        Kind::Selector,
    ))
}

/// A class or an id that a selector names: its name without the `.` or `#`, which its extent holds.
fn name(node: Node<'_>, text: &str, kind: Kind, selector: &str) -> Option<Item> {
    node.parent().filter(|holder| holder.kind() == selector)?;
    Some(Item {
        name: unescaped(&text[node.byte_range()]),
        at: node.byte_range(),
        extent: node.start_byte().saturating_sub(1)..node.end_byte(),
        kind,
        members: Vec::new(),
    })
}

fn keyframes(node: Node<'_>, text: &str) -> Option<Item> {
    let name = tree::child(node, "keyframes_name")?;
    Some(Item::new(
        unescaped(&text[name.byte_range()]),
        name,
        node,
        Kind::Keyframes,
    ))
}

/// What an at-rule declares: the `@theme` block of Tailwind v4, which holds the tokens its
/// utilities are made from, and the custom property that `@property` registers.
fn at_rule(node: Node<'_>, text: &str) -> Option<Item> {
    let keyword = tree::child(node, "at_keyword")?;
    match &text[keyword.byte_range()] {
        "@theme" => {
            let block = tree::child(node, "block")?;
            Some(Item::new(
                tree::one_line(text, keyword.start_byte()..block.start_byte()),
                keyword,
                node,
                Kind::Namespace,
            ))
        }
        "@property" => {
            let name = tree::child(node, "keyword_query")?;
            let spelled = &text[name.byte_range()];
            spelled
                .starts_with("--")
                .then(|| Item::new(spelled.to_owned(), name, node, Kind::CustomProperty))
        }
        _ => None,
    }
}

/// The name that a CSS identifier spells: a backslash escapes the next character, or up to six
/// hexadecimal digits and one space after them.
pub(super) fn unescaped(raw: &str) -> String {
    let mut name = String::with_capacity(raw.len());
    let mut characters = raw.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\\' {
            name.extend(escaped(&mut characters));
        } else {
            name.push(character);
        }
    }
    name
}

/// The character that the escape after a backslash spells.
fn escaped(characters: &mut Peekable<Chars<'_>>) -> Option<char> {
    let digits: String = std::iter::from_fn(|| characters.next_if(char::is_ascii_hexdigit))
        .take(6)
        .collect();
    if digits.is_empty() {
        return characters.next();
    }
    characters.next_if(char::is_ascii_whitespace);
    Some(
        u32::from_str_radix(&digits, 16)
            .ok()
            .and_then(char::from_u32)
            .unwrap_or(char::REPLACEMENT_CHARACTER),
    )
}

fn link(node: Node<'_>, text: &str) -> Option<Link> {
    let name = tree::child(node, "function_name")?;
    if text[name.byte_range()].eq_ignore_ascii_case("--spacing") {
        // Tailwind v4's `--spacing(4)` multiplies the `--spacing` theme token.
        return Some(Link {
            at: name.byte_range(),
            target: Destination::CustomProperty("--spacing".to_owned()),
            format: Format::CSS,
        });
    }
    let args = tree::child(node, "arguments")?;
    let argument_node = args
        .named_children(&mut args.walk())
        .find(|child| child.kind() != "comment")?;
    let kind = argument_node.kind();
    let at = argument(argument_node)?;
    let value = &text[at.clone()];
    let target = match (text[name.byte_range()].to_ascii_lowercase().as_str(), kind) {
        ("var" | "theme" | "--theme", "plain_value") if value.starts_with("--") => {
            Destination::CustomProperty(value.to_owned())
        }
        ("url", _) => Destination::Link(value.to_owned()),
        _ => return None,
    };
    Some(Link { at, target, format: Format::CSS })
}

fn argument(argument: Node<'_>) -> Option<Range<usize>> {
    let at = argument.byte_range();
    match argument.kind() {
        "string_value" if at.len() > 2 => Some(at.start + 1..at.end - 1),
        "plain_value" if !at.is_empty() => Some(at),
        _ => None,
    }
}
