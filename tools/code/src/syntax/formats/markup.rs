//! The class and id names that markup uses: the `class` and `id` attributes of HTML, JSX and the
//! templates of Svelte, Vue and Astro. A name that a program builds at run time becomes a dynamic
//! link, which stands for every name it might build, so that no answer about a class lacks it.

use std::ops::Range;

use tree_sitter::{Language, Node};

use super::{Destination, Document, Format, Link, ParseFailure, StyleName, Unread, injections, tree};

pub(super) fn tsx_language() -> Language {
    tree_sitter_typescript::LANGUAGE_TSX.into()
}

/// Names used by a static value: each word of a quoted `class` attribute, or the whole `id`.
pub(super) fn html_attribute(name: &str, value: Range<usize>, text: &str, document: &mut Document) {
    match name.to_ascii_lowercase().as_str() {
        "class" => words(text, value, document, Format::HTML, false),
        "id" => document.links.extend(static_id(text, value, Format::HTML)),
        // `style="color: var(--x)"` and `onclick` hold names that no link reads.
        _ => document.strings.push(value),
    }
}

fn static_id(text: &str, value: Range<usize>, format: Format) -> Option<Link> {
    let id = text.get(value.clone())?;
    (!id.is_empty() && !id.contains(['{', '<', '$', '&'])).then(|| Link {
        at: value,
        target: Destination::StyleName(StyleName::Id, id.to_owned()),
        format,
    })
}

/// The words of a class attribute value. A word that holds a template expression is dynamic; with
/// `expressions`, an expression that is a whole word is read as code and gives the names it spells.
fn words(text: &str, value: Range<usize>, document: &mut Document, format: Format, expressions: bool) {
    let Some(source) = text.get(value.clone()) else {
        return;
    };
    for word in split(source) {
        let at = value.start + word.start..value.start + word.end;
        let spelled = source.get(word).unwrap_or_default();
        read_word(text, (at, spelled), document, (format, expressions));
    }
}

/// How a word of a class attribute is written: plainly, as one `{...}` expression, or as text
/// around an expression.
enum Word<'a> {
    Plain,
    Expression,
    Mixed(&'a str),
}

fn classify(spelled: &str) -> Word<'_> {
    match spelled.split_once('{') {
        None => Word::Plain,
        Some(("", _)) if spelled.ends_with('}') => Word::Expression,
        Some((prefix, _)) => Word::Mixed(prefix),
    }
}

fn read_word(text: &str, (at, spelled): (Range<usize>, &str), document: &mut Document, (format, expressions): (Format, bool)) {
    match classify(spelled) {
        Word::Plain => {
            let target = Destination::StyleName(StyleName::Class, spelled.to_owned());
            document.links.push(Link { at, target, format });
        }
        Word::Expression if expressions => expression(text, at.start + 1..at.end - 1, document, format),
        Word::Expression => document
            .links
            .push(dynamic(at, StyleName::Class, "", format)),
        Word::Mixed(prefix) => document
            .links
            .push(dynamic(at, StyleName::Class, prefix, format)),
    }
}

fn dynamic(at: Range<usize>, kind: StyleName, prefix: &str, format: Format) -> Link {
    Link { at, target: Destination::DynamicStyleName(kind, prefix.to_owned()), format }
}

/// The whitespace-separated words of `value`, where a `{...}` expression is part of its word.
fn split(value: &str) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = None;
    let mut at = 0;
    while let Some(character) = value.get(at..).and_then(|rest| rest.chars().next()) {
        let width = character.len_utf8();
        if character == '{' {
            let end = braced(value, at);
            start.get_or_insert(at);
            at = end;
            continue;
        }
        match (character.is_whitespace(), start) {
            (true, Some(first)) => {
                words.push(first..at);
                start = None;
            }
            (false, None) => start = Some(at),
            _ => {}
        }
        at += width;
    }
    words.extend(start.map(|first| first..value.len()));
    words
}

/// The end of the `{...}` that opens at `at`: after its closing brace, or the end of `value`.
fn braced(value: &str, at: usize) -> usize {
    let mut depth = 0_usize;
    let mut place = at;
    while let Some(character) = value.get(place..).and_then(|rest| rest.chars().next()) {
        if matches!(character, '"' | '\'' | '`') {
            place = quoted_end(value, place, character);
            continue;
        }
        depth = depth.saturating_add_signed(brace_depth(character));
        place += character.len_utf8();
        if depth == 0 && character == '}' {
            return place;
        }
    }
    value.len()
}

const fn brace_depth(character: char) -> isize {
    match character {
        '{' => 1,
        '}' => -1,
        _ => 0,
    }
}

/// The end of the quoted string that opens at `at`: after its closing quote, or the end of `value`.
fn quoted_end(value: &str, at: usize, quote: char) -> usize {
    let mut escaped = false;
    for (place, character) in value.char_indices().skip_while(|(place, _)| *place <= at) {
        if character == quote && !escaped {
            return place + 1;
        }
        escaped = character == '\\' && !escaped;
    }
    value.len()
}

/// A file that the grammar cannot read deeply enough: all of it is unread, which matters to an
/// answer only if the file spells the name that the answer is about.
fn unread_file(format: Format, text: &str) -> Document {
    let program = format.origin().program;
    Document {
        unread: vec![Unread {
            at: 0..text.len(),
            reason: format!(
                "{} {} does not read this file",
                program.name, program.version
            ),
        }],
        ..Document::default()
    }
}

/// A JSX or TypeScript file: the class and id attributes of its elements and the strings it holds.
pub(super) fn jsx(format: Format, text: &str) -> Document {
    let Ok(syntax) = format.tolerant_syntax(text) else {
        return unread_file(format, text);
    };
    let mut document = Document::default();
    let mut handled = Vec::new();
    for node in tree::nodes(syntax.root_node()) {
        match node.kind() {
            "jsx_attribute" => handled.extend(attribute(
                (node, syntax.root_node()),
                text,
                &mut document,
                format,
            )),
            "string_fragment" => document.strings.push(node.byte_range()),
            "ERROR" => document.unread.push(Unread {
                at: node.byte_range(),
                reason: "tree-sitter-typescript 0.23.2 does not read this region".to_owned(),
            }),
            _ => {}
        }
    }
    // A constant that several attributes read gives the same links once.
    document
        .links
        .sort_by_key(|link| (link.at.start, link.at.end));
    document.links.dedup();
    let read_as_class = |link: &Link| matches!(link.target, Destination::StyleName(..)).then(|| link.at.clone());
    handled.extend(document.links.iter().filter_map(read_as_class));
    document.strings.retain(|string| {
        !handled
            .iter()
            .any(|read: &Range<usize>| read.start < string.end && string.start < read.end)
    });
    document
}

/// The names a JSX attribute uses, and the range of its value when it is a class or an id.
fn attribute((node, scope): (Node<'_>, Node<'_>), text: &str, document: &mut Document, format: Format) -> Option<Range<usize>> {
    let (name, value) = (node.named_child(0)?, node.named_child(1)?);
    if name.kind() == "jsx_namespace_name" {
        return directive(name, text, document, format).then(|| value.byte_range());
    }
    let kind = attribute_kind(text.get(name.byte_range())?)?;
    match (kind, value.kind()) {
        (StyleName::Class, "string") => value
            .named_children(&mut value.walk())
            .filter(|child| child.kind() == "string_fragment")
            .for_each(|fragment| words(text, fragment.byte_range(), document, format, false)),
        (StyleName::Id, "string") => document
            .links
            .extend(string_content(value).and_then(|at| static_id(text, at, format))),
        (_, "jsx_expression") => {
            Reader { text, shift: 0, format, kind, scope: Some(scope), depth: 0 }.read(value.named_child(0)?, document);
        }
        _ => return None,
    }
    Some(value.byte_range())
}

/// `class:name` of a JSX dialect that has directives: `name` is a class that the element has.
fn directive(name: Node<'_>, text: &str, document: &mut Document, format: Format) -> bool {
    let (Some(space), Some(class)) = (name.named_child(0), name.named_child(1)) else {
        return false;
    };
    if text.get(space.byte_range()) != Some("class") {
        return false;
    }
    let class_name = text.get(class.byte_range()).unwrap_or_default();
    document.links.push(Link {
        at: class.byte_range(),
        target: Destination::StyleName(StyleName::Class, class_name.to_owned()),
        format,
    });
    true
}

fn attribute_kind(name: &str) -> Option<StyleName> {
    match name {
        "className" | "class" | "classList" => Some(StyleName::Class),
        "id" => Some(StyleName::Id),
        _ => None,
    }
}

/// The content of a string literal, without its quotes.
fn string_content(string: Node<'_>) -> Option<Range<usize>> {
    let fragments = string
        .named_children(&mut string.walk())
        .filter(|child| child.kind() == "string_fragment")
        .map(|fragment| fragment.byte_range())
        .collect::<Vec<_>>();
    Some(fragments.first()?.start..fragments.last()?.end)
}

/// Reads an expression that gives the value of a class attribute, as far as it is a string.
#[derive(Clone, Copy)]
struct Reader<'a> {
    text: &'a str,
    /// The place of the expression's text in the file, minus where it is in `text`.
    shift: usize,
    format: Format,
    kind: StyleName,
    /// The whole program of `text`, where a constant that the expression names is declared; none
    /// for an expression read apart from its program.
    scope: Option<Node<'a>>,
    /// How many constants deep the expression read is.
    depth: usize,
}

/// The most constants that one class value is followed through: `a` holds `b`, which holds a string.
const MOST_CONSTANTS: usize = 4;

/// The nodes in which every identifier child binds a name.
const BINDING_NODES: [&str; 14] = [
    "required_parameter",
    "optional_parameter",
    "formal_parameters",
    "rest_pattern",
    "array_pattern",
    "pair_pattern",
    "assignment_pattern",
    "object_assignment_pattern",
    "import_specifier",
    "import_clause",
    "namespace_import",
    "function_declaration",
    "function_expression",
    "catch_clause",
];

/// The nodes in which one field binds a name, or may assign to one.
const BINDING_FIELDS: [(&str, &str); 5] = [
    ("variable_declarator", "name"),
    ("assignment_expression", "left"),
    ("augmented_assignment_expression", "left"),
    ("for_in_statement", "left"),
    ("arrow_function", "parameter"),
];

type ReadNode = fn(&Reader<'_>, Node<'_>, &mut Document);

/// How a value is read, by the kind of its node.
const READERS: [(&str, ReadNode); 12] = [
    ("string", |r, n, d| r.string(n, d)),
    ("identifier", |r, n, d| r.identifier(n, d)),
    ("template_string", |r, n, d| r.template(n, d)),
    ("ternary_expression", |r, n, d| r.ternary(n, d)),
    ("binary_expression", |r, n, d| r.binary(n, d)),
    ("call_expression", |r, n, d| r.arguments(n, d)),
    ("array", |r, n, d| r.elements(n, d)),
    ("object", |r, n, d| r.object(n, d)),
    ("parenthesized_expression", |r, n, d| r.wrapped(n, d)),
    ("as_expression", |r, n, d| r.wrapped(n, d)),
    ("satisfies_expression", |r, n, d| r.wrapped(n, d)),
    ("non_null_expression", |r, n, d| r.wrapped(n, d)),
];

/// Values that no class can come from.
const IGNORED: [&str; 6] = ["true", "false", "null", "undefined", "number", "comment"];

impl<'a> Reader<'a> {
    fn at(&self, node: Node<'_>) -> Range<usize> {
        node.start_byte() + self.shift..node.end_byte() + self.shift
    }

    fn spelled(&self, node: Node<'_>) -> &str {
        self.text.get(node.byte_range()).unwrap_or_default()
    }

    fn dynamic(&self, node: Node<'_>, prefix: &str, document: &mut Document) {
        document
            .links
            .push(dynamic(self.at(node), self.kind, prefix, self.format));
    }

    /// The names that the value of `node` may have: the strings it can be made from are names; any
    /// other value is dynamic.
    fn read(&self, node: Node<'_>, document: &mut Document) {
        let kind = node.kind();
        match READERS.iter().find(|(known, _)| *known == kind) {
            Some((_, read)) => read(self, node, document),
            None if IGNORED.contains(&kind) || self.passes_a_class_through(node) => {}
            None => self.dynamic(node, "", document),
        }
    }

    /// A constant that the program binds once gives the value it holds, when that is a value a class
    /// can be read from, followed at most `MOST_CONSTANTS` deep; a name that hands on the caller's
    /// class names nothing; any other name is dynamic where it is read.
    fn identifier(&self, node: Node<'_>, document: &mut Document) {
        if self.passes_a_class_through(node) {
            return;
        }
        match self.constant(self.spelled(node)) {
            Some(value) if self.depth < MOST_CONSTANTS && READERS.iter().any(|(kind, _)| *kind == value.kind()) => {
                Reader { depth: self.depth + 1, ..*self }.read(value, document);
            }
            _ => self.dynamic(node, "", document),
        }
    }

    /// The value of `const name = value` when that is the program's only binding of `name`, so no
    /// parameter, import, pattern or assignment can stand for it where it is read.
    fn constant(&self, name: &str) -> Option<Node<'a>> {
        let bindings: Vec<Node<'a>> = tree::nodes(self.scope?)
            .filter(|node| self.binds(*node, name))
            .collect();
        let [binding] = bindings.as_slice() else {
            return None;
        };
        let declarator = binding.parent()?;
        let declaration = declarator.parent()?;
        (declarator.kind() == "variable_declarator"
            && declaration.kind() == "lexical_declaration"
            && declaration
                .child(0)
                .is_some_and(|keyword| keyword.kind() == "const"))
        .then(|| declarator.child_by_field_name("value"))
        .flatten()
    }

    /// Whether `node` binds, or may assign to, `name`.
    fn binds(&self, node: Node<'_>, name: &str) -> bool {
        let identifier = match node.kind() {
            "shorthand_property_identifier_pattern" => return self.spelled(node) == name,
            "identifier" => node,
            _ => return false,
        };
        self.spelled(identifier) == name
            && identifier.parent().is_some_and(|parent| {
                BINDING_NODES.contains(&parent.kind())
                    || BINDING_FIELDS
                        .iter()
                        .any(|(kind, field)| parent.kind() == *kind && parent.child_by_field_name(field) == Some(identifier))
            })
    }

    /// A value in parentheses or with a type assertion: the value inside.
    fn wrapped(&self, node: Node<'_>, document: &mut Document) {
        node.named_child(0)
            .into_iter()
            .for_each(|inner| self.read(inner, document));
    }

    /// Either branch of `on ? "a" : "b"`; the condition names nothing.
    fn ternary(&self, node: Node<'_>, document: &mut Document) {
        ["consequence", "alternative"]
            .iter()
            .filter_map(|field| node.child_by_field_name(field))
            .for_each(|branch| self.read(branch, document));
    }

    fn elements(&self, node: Node<'_>, document: &mut Document) {
        node.named_children(&mut node.walk())
            .for_each(|element| self.read(element, document));
    }

    /// `className`, `props.className` and the like hand on a class that the caller wrote as its
    /// own attribute, where it is read.
    fn passes_a_class_through(&self, node: Node<'_>) -> bool {
        let name = match node.kind() {
            "identifier" => node,
            "member_expression" => node.child_by_field_name("property").unwrap_or(node),
            _ => return false,
        };
        matches!(self.spelled(name), "className" | "class" | "classes")
    }

    fn string(&self, node: Node<'_>, document: &mut Document) {
        for fragment in node
            .named_children(&mut node.walk())
            .filter(|child| child.kind() == "string_fragment")
        {
            let at = fragment.byte_range();
            let mut inner = Document::default();
            words(self.text, at, &mut inner, self.format, false);
            document
                .links
                .extend(inner.links.into_iter().map(|mut link| {
                    link.at = link.at.start + self.shift..link.at.end + self.shift;
                    link.target = match (link.target, self.kind) {
                        (Destination::StyleName(_, name), kind) => Destination::StyleName(kind, name),
                        (other, _) => other,
                    };
                    link.format = self.format;
                    link
                }));
        }
    }

    /// The fragments of a template literal. A substitution that is a word of its own is the value
    /// of its expression; one that touches text is dynamic, with the text before it as its prefix.
    fn template(&self, node: Node<'_>, document: &mut Document) {
        let children = node.named_children(&mut node.walk()).collect::<Vec<_>>();
        for (index, child) in children.iter().enumerate() {
            if child.kind() == "template_substitution" {
                let before = index
                    .checked_sub(1)
                    .and_then(|previous| children.get(previous));
                self.substitution((before, *child, children.get(index + 1)), document);
            } else if child.kind() == "string_fragment" {
                self.fragment(
                    *child,
                    children.get(index + 1).is_some(),
                    index > 0,
                    document,
                );
            }
        }
    }

    /// A substitution of a template literal, between the fragments (if any) that touch it.
    fn substitution(&self, (before, child, after): (Option<&Node<'_>>, Node<'_>, Option<&Node<'_>>), document: &mut Document) {
        let alone = self.spaced(before, |text| text.chars().next_back()) && self.spaced(after, |text| text.chars().next());
        if let Some(expression) = child.named_child(0).filter(|_| alone) {
            return self.read(expression, document);
        }
        let prefix = before
            .filter(|previous| previous.kind() == "string_fragment")
            .map(|previous| self.spelled(*previous))
            .and_then(|fragment| fragment.rsplit(char::is_whitespace).next())
            .unwrap_or_default();
        self.dynamic(child, prefix, document);
    }

    /// Whether the neighbour of a substitution ends the literal, or is text whose `edge` character
    /// next to the substitution is whitespace.
    fn spaced(&self, neighbour: Option<&Node<'_>>, edge: fn(&str) -> Option<char>) -> bool {
        neighbour
            .is_none_or(|node| node.kind() == "string_fragment" && edge(self.spelled(*node)).is_some_and(char::is_whitespace))
    }

    /// The static words of one fragment of a template literal: not a word that a substitution
    /// continues, before or after.
    fn fragment(&self, node: Node<'_>, followed: bool, preceded: bool, document: &mut Document) {
        let mut inner = Document::default();
        words(self.text, node.byte_range(), &mut inner, self.format, false);
        let spelled = self.spelled(node);
        let first = (preceded && !spelled.starts_with(char::is_whitespace)).then_some(0);
        let last = (followed && !spelled.ends_with(char::is_whitespace)).then(|| inner.links.len().saturating_sub(1));
        let skipped = |index: usize| Some(index) == first || Some(index) == last;
        document.links.extend(
            inner
                .links
                .into_iter()
                .enumerate()
                .filter(|(index, _)| !skipped(*index))
                .map(|(_, mut link)| {
                    link.at = link.at.start + self.shift..link.at.end + self.shift;
                    link.format = self.format;
                    link
                }),
        );
    }

    /// `&&` gives its right side; `||`, `??` and `+` give both.
    fn binary(&self, node: Node<'_>, document: &mut Document) {
        let operator = node
            .child_by_field_name("operator")
            .map(|operator| self.spelled(operator));
        let sides: &[&str] = match operator {
            Some("&&") => &["right"],
            Some("||" | "??" | "+") => &["left", "right"],
            _ => return self.dynamic(node, "", document),
        };
        sides
            .iter()
            .filter_map(|side| node.child_by_field_name(side))
            .for_each(|side| self.read(side, document));
    }

    /// The arguments of a call such as `cn("a", on && "b")`: any function is taken to join them.
    fn arguments(&self, node: Node<'_>, document: &mut Document) {
        node.child_by_field_name("arguments")
            .into_iter()
            .flat_map(|arguments| {
                arguments
                    .named_children(&mut arguments.walk())
                    .collect::<Vec<_>>()
            })
            .for_each(|argument| self.read(argument, document));
    }

    /// The keys of an object such as `{ active: on, "a b": on }`.
    fn object(&self, node: Node<'_>, document: &mut Document) {
        for member in node.named_children(&mut node.walk()) {
            match member.kind() {
                "pair" => member
                    .child_by_field_name("key")
                    .into_iter()
                    .for_each(|key| self.key(key, document)),
                "shorthand_property_identifier" => self.name(member, self.spelled(member), document),
                "comment" => {}
                _ => self.dynamic(member, "", document),
            }
        }
    }

    fn key(&self, key: Node<'_>, document: &mut Document) {
        match key.kind() {
            "property_identifier" => self.name(key, self.spelled(key), document),
            "string" => self.string(key, document),
            _ => self.dynamic(key, "", document),
        }
    }

    fn name(&self, node: Node<'_>, name: &str, document: &mut Document) {
        document.links.push(Link {
            at: self.at(node),
            target: Destination::StyleName(self.kind, name.to_owned()),
            format: self.format,
        });
    }
}

/// An expression of a template attribute, read as TypeScript where it is written.
fn expression(text: &str, at: Range<usize>, document: &mut Document, format: Format) {
    let Some(source) = text.get(at.clone()) else {
        return;
    };
    let wrapped = format!("({source})");
    let Some(syntax) = tree::parse_tree(&wrapped, &tsx_language()).filter(|syntax| !syntax.root_node().has_error()) else {
        document
            .links
            .push(dynamic(at, StyleName::Class, "", format));
        return;
    };
    let Some(inner) = tree::nodes(syntax.root_node()).find(|node| node.kind() == "parenthesized_expression") else {
        return;
    };
    // The wrapped text has one more byte before the expression than the file has.
    let reader =
        Reader { text: &wrapped, shift: at.start.saturating_sub(1), format, kind: StyleName::Class, scope: None, depth: 0 };
    inner
        .named_child(0)
        .into_iter()
        .for_each(|node| reader.read(node, document));
}

/// A component template: the class and id attributes of its elements and the `<style>` blocks.
pub(super) fn template(format: Format, text: &str) -> Result<Document, ParseFailure> {
    let masked = mask(text);
    let Ok(syntax) = format.tolerant_syntax(&masked) else {
        return Ok(unread_file(format, text));
    };
    let root = syntax.root_node();
    let mut document = Document::default();
    for node in tree::nodes(root).filter(|node| node.kind() == "attribute") {
        template_attribute(node, text, format, &mut document);
    }
    for injection in injections::html(root, &masked)? {
        embedded(injection, text, &mut document);
    }
    Ok(document)
}

/// The tags of a server template: the code between an opening and a closing delimiter.
pub(super) type Tags = [(&'static str, &'static str)];

/// A server template, such as an ERB view: its own tags are code, not markup, so each is blanked to
/// `{xxx}` of the same length, which the reader of component templates takes for a built-at-run-time
/// word where it stands in a class attribute; an output tag whose value is one string literal keeps
/// the literal's text in place. The tags are kept as strings, which hold any name that the program
/// spells.
pub(super) fn server(format: Format, text: &str, tags: &Tags) -> Result<Document, ParseFailure> {
    let mut blanked = text.to_owned();
    let mut code = Vec::new();
    let mut from = 0;
    while let Some((start, close)) = next_tag(text, from, tags) {
        let end = text[start..]
            .find(close)
            .map_or(text.len(), |found| start + found + close.len());
        let blank = literal_output(&text[start..end]).unwrap_or_else(|| format!("{{{}}}", "x".repeat(end - start - 2)));
        blanked.replace_range(start..end, &blank);
        code.push(start..end);
        from = end;
    }
    let mut document = template(format, &blanked)?;
    document.strings.extend(code);
    Ok(document)
}

/// An output tag whose value is one string literal, kept or dropped by a trailing `if` or `unless`,
/// as text of its length: `<%= "shake" if alert %>` builds `shake` or nothing, so only the literal's
/// text stays, in its place. An interpolation ends the literal's text with a run-time `{xxx}`, so
/// `"bubble--#{source}"` builds a class that starts `bubble--`.
fn literal_output(tag: &str) -> Option<String> {
    let code = tag
        .strip_prefix("<%=")
        .and_then(|code| code.strip_suffix("%>"))?
        .trim_end_matches('-');
    let literal = code.trim_start();
    let quote = literal
        .chars()
        .next()
        .filter(|quote| matches!(quote, '"' | '\''))?;
    let (body, rest) = literal
        .get(1..)
        .and_then(|inside| inside.split_once(quote))?;
    let rest = rest.trim();
    let kept = rest.is_empty() || ["if ", "unless "].iter().any(|word| rest.starts_with(word));
    (kept && !body.contains('\\')).then_some(())?;
    let start = "<%=".len() + code.len() - literal.len() + 1;
    // An interpolation, which only a double-quoted literal has, ends the text with `{xxx}`.
    let (text, end) = match body.split_once("#{").filter(|_| quote == '"') {
        None => (body.to_owned(), start + body.len()),
        Some((prefix, _)) => (
            format!(
                "{prefix}{{{}}}",
                "x".repeat(tag.len() - start - prefix.len() - 2)
            ),
            tag.len(),
        ),
    };
    let mut blank = " ".repeat(tag.len());
    blank.replace_range(start..end, &text);
    Some(blank)
}

/// The start of the first tag at or after `from`, and the delimiter that closes it.
fn next_tag<'a>(text: &str, from: usize, tags: &'a Tags) -> Option<(usize, &'a str)> {
    tags.iter()
        .filter_map(|(open, close)| Some((from + text[from..].find(open)?, *close)))
        .min_by_key(|(start, _)| *start)
}

/// A file of a language that Code Belt does not read for class names: all of it is a string, so a name
/// that it spells is a place where a use may hide.
pub(super) fn spelled_text(text: &str) -> Document {
    Document { strings: std::iter::once(0..text.len()).collect(), ..Document::default() }
}

/// A block of a component: a style block is read as CSS, a script is kept for a search of its
/// strings, and any other language is unread.
fn embedded(injection: injections::Injection, text: &str, document: &mut Document) {
    match injection.language.to_ascii_lowercase().as_str() {
        "css" => injection.append(text, document),
        "javascript" => document.strings.push(injection.at),
        _ => injection.append_result(Err(ParseFailure::Syntax), document),
    }
}

/// The text with the inside of each `={...}` value blanked to letters, so that the HTML grammar,
/// which ends an unquoted value at a space or a quote, reads the attribute whole. The offsets of
/// the text are kept.
fn mask(text: &str) -> String {
    let mut masked = text.to_owned();
    for (at, _) in text.match_indices("={") {
        let end = braced(text, at + 1);
        let inside = at + 2..end.saturating_sub(1).max(at + 2);
        masked.replace_range(inside.clone(), &"x".repeat(inside.len()));
    }
    masked
}

/// An unquoted value that opens with a brace runs to the closing brace, spaces included.
fn widened(text: &str, value: Range<usize>) -> Range<usize> {
    match text.get(value.start..) {
        Some(rest) if rest.starts_with('{') => value.start..value.start + braced(rest, 0),
        _ => value,
    }
}

fn template_attribute(node: Node<'_>, text: &str, format: Format, document: &mut Document) {
    let Some((name, value)) = attribute_value(node, text) else {
        return;
    };
    match name {
        "class" => words(text, value, document, format, true),
        "id" => document.links.extend(static_id(text, value, format)),
        ":class" | "v-bind:class" | "class:list" => expression(text, value, document, format),
        _ => directive_link(node, name, format).map_or_else(
            || document.strings.push(value),
            |link| document.links.push(link),
        ),
    }
}

/// The link of a `class:name` directive to the class it toggles.
fn directive_link(node: Node<'_>, name: &str, format: Format) -> Option<Link> {
    let at = node_directive(node, name)?;
    let class = name.strip_prefix("class:")?;
    Some(Link { at, target: Destination::StyleName(StyleName::Class, class.to_owned()), format })
}

/// The name of an attribute and its value, where an unquoted `{...}` runs to its closing brace.
fn attribute_value<'a>(node: Node<'_>, text: &'a str) -> Option<(&'a str, Range<usize>)> {
    let name = text.get(tree::child(node, "attribute_name")?.byte_range())?;
    let value = tree::child(node, "attribute_value").or_else(|| {
        tree::child(
            tree::child(node, "quoted_attribute_value")?,
            "attribute_value",
        )
    })?;
    Some((name, widened(text, value.byte_range())))
}

/// The place of the class that a `class:name` attribute switches, when `name` is one.
fn node_directive(node: Node<'_>, name: &str) -> Option<Range<usize>> {
    let class = name
        .strip_prefix("class:")
        .filter(|class| !class.is_empty())?;
    let start = node.start_byte() + "class:".len();
    Some(start..start + class.len())
}
