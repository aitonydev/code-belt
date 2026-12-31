//! The tree-sitter grammar that parses one file for `match`. A language has one grammar for its
//! pattern, and a file of the language is parsed by the grammar of its extension: `.tsx` is TSX,
//! and the other TypeScript extensions are TypeScript. A file of another language is not searched.

use std::borrow::Cow;

use ast_grep_core::matcher::PatternBuilder;
use ast_grep_core::tree_sitter::{LanguageExt, StrDoc, TSLanguage};
use ast_grep_core::{AstGrep, Language, Node, Pattern, PatternError};
use code_contract::LanguageName;

/// The character that stands for a metavariable's `$` in a pattern of a grammar whose syntax has no
/// `$`. It must be a letter of that grammar: tree-sitter-rust names are ASCII only, and a Markdown
/// heading breaks on it, so those keep `$`.
const EXPANDO: char = 'µ';

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum Grammar {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
    Java,
    Ruby,
    Bash,
    Css,
    Html,
    Json,
    Yaml,
    Sql,
    Markdown,
}

/// The extensions of each language's files, and the grammar that parses each kind. The first row
/// for a language is its default grammar. A file whose extension a language does not list is not
/// of that language.
const FILES: &[(LanguageName, &[&str], Grammar)] = &[
    (LanguageName::Rust, &["rs"], Grammar::Rust),
    (
        LanguageName::TypeScript,
        &["ts", "mts", "cts"],
        Grammar::TypeScript,
    ),
    (LanguageName::TypeScript, &["tsx"], Grammar::Tsx),
    (
        LanguageName::JavaScript,
        &["js", "jsx", "mjs", "cjs"],
        Grammar::JavaScript,
    ),
    (LanguageName::Python, &["py", "pyi"], Grammar::Python),
    (LanguageName::Go, &["go"], Grammar::Go),
    (LanguageName::Java, &["java"], Grammar::Java),
    (
        LanguageName::Ruby,
        &["rb", "rake", "gemspec", "ru"],
        Grammar::Ruby,
    ),
    (LanguageName::Bash, &["sh", "bash"], Grammar::Bash),
    (LanguageName::Css, &["css"], Grammar::Css),
    (LanguageName::Html, &["html", "htm"], Grammar::Html),
    (LanguageName::Json, &["json"], Grammar::Json),
    (LanguageName::Yaml, &["yml", "yaml"], Grammar::Yaml),
    (LanguageName::Sql, &["sql"], Grammar::Sql),
    (
        LanguageName::Markdown,
        &["md", "markdown"],
        Grammar::Markdown,
    ),
];

impl Grammar {
    /// The grammar of a file of a language, by its extension, or none when the file is not of that
    /// language.
    pub(crate) fn for_path(language: LanguageName, path: &std::path::Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        FILES
            .iter()
            .find(|(known, extensions, _)| *known == language && extensions.contains(&extension))
            .map(|(_, _, grammar)| *grammar)
    }

    /// Every grammar that the files of a language are read with, the default one first. A language
    /// whose files differ in grammar, such as TypeScript with its `.tsx`, compiles a pattern for each.
    pub(crate) fn all_for(language: LanguageName) -> Vec<Self> {
        FILES
            .iter()
            .filter(|(known, _, _)| *known == language)
            .map(|(_, _, grammar)| *grammar)
            .collect()
    }

    /// Whether a match can spell a word of its pattern in other letter case.
    pub(super) const fn ignores_case(self) -> bool {
        matches!(self, Self::Css | Self::Html | Self::Sql)
    }

    /// The character that a pattern of this grammar writes for a metavariable's `$`.
    const fn expando(self) -> char {
        match self {
            Self::TypeScript | Self::Tsx | Self::JavaScript | Self::Java | Self::Bash | Self::Markdown | Self::Sql => '$',
            // Rust reads `$A` only where an expression stands, not as a name in a path or a field.
            Self::Rust | Self::Python | Self::Go | Self::Ruby | Self::Css | Self::Html | Self::Json | Self::Yaml => EXPANDO,
        }
    }

    fn ts_language(self) -> TSLanguage {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Go => tree_sitter_go::LANGUAGE.into(),
            Self::Java => tree_sitter_java::LANGUAGE.into(),
            Self::Ruby => tree_sitter_ruby::LANGUAGE.into(),
            Self::Bash => tree_sitter_bash::LANGUAGE.into(),
            Self::Css => tree_sitter_css::LANGUAGE.into(),
            Self::Html => tree_sitter_html::LANGUAGE.into(),
            Self::Json => tree_sitter_json::LANGUAGE.into(),
            Self::Yaml => tree_sitter_yaml::LANGUAGE.into(),
            Self::Sql => tree_sitter_sequel::LANGUAGE.into(),
            Self::Markdown => tree_sitter_md::LANGUAGE.into(),
        }
    }
}

/// A grammar as the matcher sees it. The matcher reads node kinds and field names from the
/// grammar, so one value serves to compile a pattern and to parse a file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Structure(pub(crate) Grammar);

impl<'de> serde::Deserialize<'de> for Structure {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        let name = <String as serde::Deserialize>::deserialize(decoder)?.to_ascii_lowercase();
        if name == "tsx" {
            return Ok(Self(Grammar::Tsx));
        }
        let language = LanguageName::from_name(&name)
            .ok_or_else(|| serde::de::Error::custom("the rule names an unsupported Code Belt language"))?;
        Grammar::all_for(language)
            .first()
            .copied()
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom("the rule language has no grammar"))
    }
}

impl Structure {
    pub(crate) fn language(self) -> Option<LanguageName> {
        FILES
            .iter()
            .find_map(|(language, _, grammar)| (*grammar == self.0).then_some(*language))
    }

    /// A Go pattern as a statement of a function body, with the kind of node that it is there, or
    /// none where it is no single statement. Go reads `fmt.Println(x)` as a call in a body and as a
    /// type conversion at the top of a file, so a pattern read at the top would match no call.
    pub(crate) fn in_a_body(self, pattern: &str) -> Option<(String, String)> {
        if self.0 != Grammar::Go {
            return None;
        }
        let context = format!("func code() {{ {pattern} }}");
        let tree = AstGrep::doc(StrDoc::try_new(&context, self).ok()?);
        let root = tree.root();
        if root.get_inner_node().has_error() {
            return None;
        }
        let node = innermost(root.dfs().find(|node| node.kind() == "statement_list")?);
        let first = root.dfs().find(|other| other.kind_id() == node.kind_id())?;
        let kind = node.kind().into_owned();
        (kind != "statement_list" && first.node_id() == node.node_id()).then(|| (context.clone(), kind))
    }
}

/// The node that a pattern of one node is: the last on the way down while each has one named child.
fn innermost(node: Node<'_, StrDoc<Structure>>) -> Node<'_, StrDoc<Structure>> {
    let mut children = node.children();
    match (children.next(), children.next()) {
        (Some(only), None) if only.is_named() => innermost(only),
        _ => {
            drop(children);
            node
        }
    }
}

impl Language for Structure {
    fn kind_to_id(&self, kind: &str) -> u16 {
        self.0.ts_language().id_for_node_kind(kind, true)
    }

    fn field_to_id(&self, field: &str) -> Option<u16> {
        self.0
            .ts_language()
            .field_id_for_name(field)
            .map(std::num::NonZero::<u16>::get)
    }

    fn build_pattern(&self, builder: &PatternBuilder<'_>) -> Result<Pattern, PatternError> {
        let mut body = None;
        let pattern = builder.build(|source| {
            body = self.in_a_body(source);
            StrDoc::try_new(source, *self)
        });
        match body {
            Some((context, kind)) => Pattern::contextual(&context, &kind, *self),
            None => pattern,
        }
    }

    fn expando_char(&self) -> char {
        self.0.expando()
    }

    fn pre_process_pattern<'q>(&self, query: &'q str) -> Cow<'q, str> {
        let expando = self.0.expando();
        if expando == '$' {
            return Cow::Borrowed(query);
        }
        let mut out = String::with_capacity(query.len());
        let mut chars = query.chars().peekable();
        while let Some(c) = chars.next() {
            let begins_metavariable = c == '$'
                && chars
                    .peek()
                    .is_some_and(|next| is_metavariable_start(*next));
            out.push(if begins_metavariable { expando } else { c });
        }
        Cow::Owned(out)
    }
}

/// The characters that may follow a `$` that begins a metavariable: a name in upper case, an
/// underscore, or a further `$` of a variadic metavariable.
const fn is_metavariable_start(c: char) -> bool {
    c.is_ascii_uppercase() || c == '_' || c == '$'
}

impl LanguageExt for Structure {
    fn get_ts_language(&self) -> TSLanguage {
        self.0.ts_language()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use code_contract::LanguageName;

    use super::Grammar;

    #[test]
    fn tsx_has_its_own_file_grammar_and_typescript_default() {
        assert_eq!(
            Grammar::for_path(LanguageName::TypeScript, Path::new("src/app.tsx")),
            Some(Grammar::Tsx)
        );
        assert_eq!(
            Grammar::for_path(LanguageName::TypeScript, Path::new("src/app.ts")),
            Some(Grammar::TypeScript)
        );
        assert_eq!(
            Grammar::all_for(LanguageName::TypeScript),
            [Grammar::TypeScript, Grammar::Tsx]
        );
        assert_eq!(
            Grammar::for_path(LanguageName::TypeScript, Path::new("src/app.js")),
            None
        );
    }
}
