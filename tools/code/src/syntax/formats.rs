//! Declarations and links read from the syntax of a format file.

use std::{
    cmp::Reverse,
    collections::BTreeSet,
    ops::Range,
    path::Path,
    sync::{Arc, LazyLock},
};

use code_contract::{EvidenceSource, LanguageName, Origin, Provider};
use tree_sitter::{Language, Node, Tree};

use super::{language, outline, recent::Recent, tree};

mod code_blocks;
mod css;
mod injections;
mod json;
pub(crate) mod link;
mod mapping;
mod markdown;
mod markup;
pub(crate) mod names;
mod rst;
mod sql;
mod web;

pub(crate) use code_contract::SymbolKind as Kind;
pub(crate) use json::json_keys;
pub(crate) use sql::dialect::{SqlDialect, declared as declared_sql_dialect};
pub(crate) use sql::mentions::{Wanted, unmatched as unmatched_mentions};
pub(crate) use sql::{may_name_relation, table_name};

const FORMAT_DEPTH: u32 = 64;

/// The documents of a few workspaces. One takes up to a few times the bytes of its text.
const KEPT_BYTES: u64 = 16 * 1024 * 1024;

/// The reader of the files with each set of extensions, for the names that they use.
const MARKUP: [(&[&str], Format); 5] = [
    (
        &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"],
        Format::TSX,
    ),
    (&["svelte", "vue", "astro"], Format::TEMPLATE),
    (&["erb", "ejs", "rhtml"], Format::ERB),
    (
        &[
            "hbs",
            "handlebars",
            "mustache",
            "njk",
            "nunjucks",
            "twig",
            "jinja",
            "jinja2",
            "j2",
            "liquid",
            "gohtml",
        ],
        Format::BRACES,
    ),
    (&["php", "phtml"], Format::PHP),
];

/// Extensions of files that may use a class, an id or a custom property but that no reader here
/// reads: templates without markup syntax, MDX, other languages' views, and stylesheet dialects.
const SPELLED_EXTENSIONS: [&str; 24] = [
    "mdx", "haml", "slim", "pug", "jade", "scss", "sass", "less", "styl", "stylus", "pcss", "postcss", "kt", "kts", "cs",
    "cshtml", "razor", "swift", "scala", "ex", "exs", "heex", "leex", "dart",
];

/// A reader of markup that the HTML grammar parses, with the reader `$read`.
macro_rules! html_markup {
    ($read:expr) => {
        Format(&Grammar {
            name: LanguageName::Html,
            package: "tree-sitter-html",
            version: "0.23.2",
            language: || (Format::HTML.0.language)(),
            mapping: None,
            read: $read,
        })
    };
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Format(&'static Grammar);

impl PartialEq for Format {
    fn eq(&self, other: &Self) -> bool {
        self.0.name == other.0.name
    }
}

impl Eq for Format {}

#[derive(Debug)]
struct Grammar {
    name: LanguageName,
    package: &'static str,
    version: &'static str,
    language: fn() -> Language,
    mapping: Option<mapping::MappingReader>,
    read: fn(Format, &str, Option<SqlDialect>) -> Result<Document, ParseFailure>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub name: String,
    pub at: Range<usize>,
    pub extent: Range<usize>,
    pub kind: Kind,
    pub members: Vec<Self>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Link(String),
    CustomProperty(String),
    /// A class, an id or a keyframes name that a stylesheet or markup spells.
    StyleName(StyleName, String),
    /// A class or id that markup builds at run time, as far as it is known: the text that every
    /// name it may build starts with, or empty.
    DynamicStyleName(StyleName, String),
    Table(Vec<String>),
    QueryTable(Vec<String>),
    Column {
        table: String,
        name: String,
    },
    MissingColumn {
        table: String,
        name: String,
    },
    UnresolvedColumn(&'static str),
}

/// What a name of a stylesheet names besides a custom property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StyleName {
    Class,
    Id,
    Keyframes,
}

impl StyleName {
    /// The kind of the declaration that a stylesheet makes of this name.
    pub(crate) const fn declared(self) -> Kind {
        match self {
            Self::Class => Kind::Class,
            Self::Id => Kind::Id,
            Self::Keyframes => Kind::Keyframes,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Link {
    pub at: Range<usize>,
    pub target: Destination,
    pub format: Format,
}

#[derive(Debug, Default)]
pub(crate) struct Document {
    pub items: Vec<Item>,
    pub links: Vec<Link>,
    pub unparsed_injections: Vec<InjectionGap>,
    pub unread: Vec<Unread>,
    pub sql_relation_names: BTreeSet<Vec<String>>,
    /// The text of markup and code where a class, an id or a custom property could be spelled
    /// without a link that names it: string contents, and attribute values that no link reads.
    pub strings: Vec<Range<usize>>,
}

/// A construct of the file that Code Belt does not read. The answer that lacks it is incomplete.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unread {
    pub at: Range<usize>,
    pub reason: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct InjectionGap {
    pub at: Range<usize>,
    pub language: String,
}

/// Fence labels of text that a program printed or that a person typed: no language, so no declaration
/// and no use.
const TRANSCRIPTS: [&str; 9] = [
    "console",
    "diff",
    "log",
    "output",
    "plain",
    "plaintext",
    "snapshot",
    "text",
    "txt",
];

impl InjectionGap {
    pub(crate) fn is_transcript(&self) -> bool {
        TRANSCRIPTS.contains(&self.language.to_ascii_lowercase().as_str())
    }

    /// Whether the outline of the document lacks declarations because of this block. A diagram, a
    /// transcript or a Markdown example holds none that Code Belt would list; it can still spell a name.
    pub(crate) fn hides_declarations(&self) -> bool {
        language::of_extension(&self.language) == Some(LanguageName::Bash)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ParseFailure {
    Syntax,
    UnknownSqlDialect(Option<String>),
}

impl Format {
    pub(crate) const HTML: Self = Self(&Grammar {
        name: LanguageName::Html,
        package: "tree-sitter-html",
        version: "0.23.2",
        language: || tree_sitter_html::LANGUAGE.into(),
        mapping: None,
        read: |format, text, _| web::html(format.syntax(text)?.root_node(), text),
    });
    pub(crate) const CSS: Self = Self(&Grammar {
        name: LanguageName::Css,
        package: "tree-sitter-css",
        version: "0.25.0",
        language: || tree_sitter_css::LANGUAGE.into(),
        mapping: None,
        read: |format, text, _| css::read(format, text),
    });
    const SQL: Self = Self(&Grammar {
        name: LanguageName::Sql,
        package: "tree-sitter-sequel",
        version: "0.3.13",
        language: || tree_sitter_sequel::LANGUAGE.into(),
        mapping: None,
        read: sql::read,
    });
    const JSON: Self = Self(&Grammar {
        name: LanguageName::Json,
        package: "tree-sitter-json",
        version: "0.24.8",
        language: || tree_sitter_json::LANGUAGE.into(),
        mapping: Some(mapping::MappingReader::JSON),
        read: |format, text, _| mapping::read(format, format.syntax(text)?.root_node(), text),
    });
    const YAML: Self = Self(&Grammar {
        name: LanguageName::Yaml,
        package: "tree-sitter-yaml",
        version: "0.7.2",
        language: || tree_sitter_yaml::LANGUAGE.into(),
        mapping: Some(mapping::MappingReader::YAML),
        read: |format, text, _| mapping::read(format, format.syntax(text)?.root_node(), text),
    });
    pub(crate) const MARKDOWN: Self = Self(&Grammar {
        name: LanguageName::Markdown,
        package: "tree-sitter-md",
        version: "0.5.4",
        language: || tree_sitter_md::LANGUAGE.into(),
        mapping: None,
        read: |format, text, _| markdown::read(format.tolerant_syntax(text)?.root_node(), text),
    });
    /// JSX and code with strings, read only for the class and id names that it uses. It is not a
    /// format of a file that `of` finds: `markup_of` finds it.
    const TSX: Self = Self(&Grammar {
        name: LanguageName::TypeScript,
        package: "tree-sitter-typescript",
        version: "0.23.2",
        language: markup::tsx_language,
        mapping: None,
        read: |format, text, _| Ok(markup::jsx(format, text)),
    });
    /// The template of a Svelte, Vue or Astro component, read only for the class and id names that
    /// it uses and for its style blocks.
    const TEMPLATE: Self = html_markup!(|format, text, _| markup::template(format, text));
    /// An ERB or EJS view: markup with `<% %>` code in it.
    const ERB: Self = html_markup!(|format, text, _| markup::server(format, text, &[("<%", "%>")]));
    /// A Handlebars, Nunjucks, Twig, Jinja or Liquid view: markup with `{{ }}`, `{% %}` and
    /// `{# #}` code in it.
    const BRACES: Self =
        html_markup!(|format, text, _| markup::server(format, text, &[("{{", "}}"), ("{%", "%}"), ("{#", "#}")]));
    /// A PHP view: markup with `<?php ?>` code in it.
    const PHP: Self = html_markup!(|format, text, _| markup::server(format, text, &[("<?", "?>")]));
    /// A file in a language that Code Belt reads for nothing but a spelling of a name: a script, a
    /// template with no markup syntax to read, or a stylesheet dialect.
    const SPELLED: Self = Self(&Grammar {
        name: LanguageName::Html,
        package: "Code Belt",
        version: env!("CARGO_PKG_VERSION"),
        language: || (Self::HTML.0.language)(),
        mapping: None,
        read: |_, text, _| Ok(markup::spelled_text(text)),
    });
    const ALL: [Self; 6] = [
        Self::HTML,
        Self::CSS,
        Self::SQL,
        Self::JSON,
        Self::YAML,
        Self::MARKDOWN,
    ];

    pub(crate) fn of(path: &Path) -> Option<Self> {
        language::of(path).and_then(Self::from_language)
    }

    /// The reader of a file that uses class and id names without being a format: code with JSX and
    /// the templates of components.
    pub(crate) fn markup_of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        MARKUP
            .iter()
            .find(|(extensions, _)| extensions.contains(&extension.as_str()))
            .map(|(_, format)| *format)
            .or_else(|| {
                (SPELLED_EXTENSIONS.contains(&extension.as_str()) || language::of_extension(&extension).is_some())
                    .then_some(Self::SPELLED)
            })
    }

    fn from_extension(extension: &str) -> Option<Self> {
        language::of_extension(extension).and_then(Self::from_language)
    }

    pub(crate) fn from_language(language: LanguageName) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|format| format.language_name() == language)
    }

    pub(crate) const fn language_name(self) -> LanguageName {
        self.0.name
    }

    pub(crate) fn origin(self) -> Origin {
        Origin {
            source: EvidenceSource::Syntax,
            program: Provider { name: self.0.package.to_owned(), version: self.0.version.to_owned() },
        }
    }

    /// Whether a file of this format is SQL, whose dialect its project declares.
    pub(crate) fn is_sql(self) -> bool {
        self == Self::SQL
    }

    pub(crate) fn meaning_origin(self) -> Origin {
        if self == Self::SQL {
            return sql::origin();
        }
        self.origin()
    }

    pub(crate) fn parse(self, text: &str) -> Result<Document, ParseFailure> {
        self.parse_in(text, None)
    }

    /// Parses a file of a project that declares `sql` as its SQL dialect.
    pub(crate) fn parse_in(self, text: &str, sql: Option<SqlDialect>) -> Result<Document, ParseFailure> {
        let mut document = (self.0.read)(self, text, sql)?;
        document.items = nest(document.items);
        document.links.sort_by_key(|link| link.at.start);
        Ok(document)
    }

    /// `parse_in`, kept while a text of the same bytes is asked for again.
    pub(crate) fn kept(self, text: &str, sql: Option<SqlDialect>) -> Result<Arc<Document>, ParseFailure> {
        type Read = Result<Arc<Document>, ParseFailure>;
        static DOCUMENTS: LazyLock<Recent<(usize, Option<SqlDialect>), Read>> = LazyLock::new(|| Recent::within(KEPT_BYTES));
        // Two readers of markup share one name, so the address of the grammar tells them apart.
        let how = (std::ptr::from_ref(self.0).addr(), sql);
        DOCUMENTS.of(text, how, || self.parse_in(text, sql).map(Arc::new))
    }

    /// The text of a stylesheet or a SQL file with each statement that its grammar misreads blanked or
    /// repaired to text of the same length, so that a tree of it holds every other statement at its
    /// own bytes. `None` for a format whose reader does not read past such a statement.
    pub(crate) fn readable(self, text: &str) -> Option<Result<String, ParseFailure>> {
        match self.language_name() {
            LanguageName::Css => Some(css::readable(self, text).map(|(source, _)| source)),
            LanguageName::Sql => Some(sql::readable(self, text)),
            _ => None,
        }
    }

    fn read(self, text: &str) -> Result<Document, ParseFailure> {
        (self.0.read)(self, text, None)
    }

    /// The syntax tree with any error nodes the grammar leaves, for a reader that checks each
    /// statement on its own.
    fn tolerant_syntax(self, text: &str) -> Result<Tree, ParseFailure> {
        let tree = tree::parse_tree(text, &self.language()).ok_or(ParseFailure::Syntax)?;
        tree::within_depth(tree.root_node(), FORMAT_DEPTH)
            .then_some(tree)
            .ok_or(ParseFailure::Syntax)
    }

    fn syntax(self, text: &str) -> Result<Tree, ParseFailure> {
        let tree = tree::parse(text, &self.language()).ok_or(ParseFailure::Syntax)?;
        tree::within_depth(tree.root_node(), FORMAT_DEPTH)
            .then_some(tree)
            .ok_or(ParseFailure::Syntax)
    }

    pub(super) fn language(self) -> Language {
        (self.0.language)()
    }
}

impl Item {
    fn new(name: String, at: Node<'_>, extent: Node<'_>, kind: Kind) -> Self {
        Self { name, at: at.byte_range(), extent: extent.byte_range(), kind, members: Vec::new() }
    }

    fn outlined(&self, text: &str) -> outline::Item {
        let name = ait_core::redact::redact(&self.name);
        let head = text
            .get(self.extent.start..self.at.end)
            .unwrap_or_else(|| name.text());
        outline::Item {
            name: names::encode(name.text()),
            start: self.at.start,
            end: self.at.end,
            kind: self.kind,
            exported: false,
            head: head.split_whitespace().collect::<Vec<_>>().join(" "),
            detail: None,
            node: (self.extent.start, self.extent.end),
            members: self
                .members
                .iter()
                .map(|member| member.outlined(text))
                .collect(),
            tags: Vec::new(),
            sources: None,
        }
    }
}

impl Document {
    pub(crate) const fn fully_read(&self) -> bool {
        self.unread.is_empty() && self.unparsed_injections.is_empty()
    }

    pub(crate) fn declarations(&self) -> Vec<(Vec<&str>, &Item)> {
        fn collect<'item>(items: &'item [Item], holders: &[&'item str], result: &mut Vec<(Vec<&'item str>, &'item Item)>) {
            for item in items {
                let mut name = holders.to_vec();
                name.push(item.name.as_str());
                result.push((name.clone(), item));
                collect(&item.members, &name, result);
            }
        }

        let mut declarations = Vec::new();
        collect(&self.items, &[], &mut declarations);
        declarations
    }

    pub(crate) fn outline(&self, text: &str) -> outline::Outline {
        outline::Outline { items: self.items.iter().map(|item| item.outlined(text)).collect(), ..outline::Outline::default() }
    }

    fn append_at(&mut self, embedded: Self, offset: usize) {
        self.sql_relation_names.extend(embedded.sql_relation_names);
        for mut item in embedded.items {
            shift(&mut item.at, offset);
            shift(&mut item.extent, offset);
            self.items.push(item);
        }
        for mut link in embedded.links {
            shift(&mut link.at, offset);
            self.links.push(link);
        }
        for mut gap in embedded.unparsed_injections {
            shift(&mut gap.at, offset);
            self.unparsed_injections.push(gap);
        }
        for mut unread in embedded.unread {
            shift(&mut unread.at, offset);
            self.unread.push(unread);
        }
        for mut string in embedded.strings {
            shift(&mut string, offset);
            self.strings.push(string);
        }
    }
}

const fn shift(bytes: &mut Range<usize>, offset: usize) {
    bytes.start += offset;
    bytes.end += offset;
}

fn nest(mut items: Vec<Item>) -> Vec<Item> {
    items.sort_by_key(|item| (item.extent.start, Reverse(item.extent.end), item.at.start));
    let mut roots: Vec<Item> = Vec::new();
    for mut parent in items.into_iter().rev() {
        while let Some(last) = roots.last()
            && last.extent.start < parent.extent.end
            && last.extent.end <= parent.extent.end
            && last.extent != parent.extent
        {
            parent.members.extend(roots.pop());
        }
        roots.push(parent);
    }
    roots.reverse();
    roots
}

#[cfg(test)]
pub(super) mod tests;
