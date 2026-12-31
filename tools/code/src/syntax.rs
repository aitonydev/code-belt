//! The syntax of one source file, read from its syntax tree and never from the text of a line.
//!
//! It answers two questions. Which places of a file declare a name, and which of them declare
//! one symbol? And for a name: which of its occurrences are identifiers of code, and which
//! bindings take a property with that name out of an object? A place is a range of bytes;
//! `workspace` turns it into a position.
//!
//! A place is a declaration because the tree says so: the name of a function, a class, a
//! variable, a parameter, a type, an enum or a namespace, or the key of a member. A call, a
//! write and a key of an object literal are other nodes, so none of them can be taken for a
//! declaration, wherever it stands on its line.

pub(crate) mod formats;
pub(crate) mod forwarding;
pub(crate) mod handler;
pub(crate) mod outline;
pub(crate) mod rust;
pub(crate) mod svelte_script;
mod tree;
pub(crate) mod usage;
pub(crate) mod vue_script;

use std::collections::HashSet;
use std::path::Path;

use code_contract::{EvidenceSource, LanguageName, Origin, Provider, WorkspacePath};
use oxc::{
    allocator::Allocator,
    ast::ast::Program,
    parser::{ParseOptions, Parser},
    span::SourceType,
    syntax::module_record::ModuleRecord,
};

use declare::Declarations;

pub(crate) mod bash;
mod declare;
pub(crate) mod embedded;
mod exports;
pub(crate) mod language;
mod names;
mod names_all;
pub(crate) use names_all::escaped_literals;
mod node;
pub(crate) mod python;
pub(crate) mod recent;
mod snippet;
pub(crate) mod spelling;
mod tagged;
pub(crate) use exports::{export_sites, exports_under_own_name};
pub(crate) use names::{Kept, name_in_file};
pub(crate) use node::{
    Alone, declaration_count, declaration_span, declared_alone, declared_beside, go_deleted_span, parses_cleanly,
};
pub(crate) use snippet::outline_of;
pub(crate) use tagged::{Extraction, Links, go_alias_names, hidden_method, ruby_code, unextractable};
#[cfg(test)]
mod tests;

/// The identity of the Oxc parser linked into Code Belt.
pub(crate) fn origin() -> Origin {
    Origin { source: EvidenceSource::ExactSyntax, program: Provider { name: "oxc".to_owned(), version: "0.165.1".to_owned() } }
}

pub(crate) fn origin_for(file: &WorkspacePath) -> Origin {
    match language::of(Path::new(file.as_str())) {
        Some(LanguageName::Rust) => rust::origin(),
        language => language.and_then(syntax_only_origin).unwrap_or_else(origin),
    }
}

fn is_rust(file: &WorkspacePath) -> bool {
    language::of(Path::new(file.as_str())) == Some(LanguageName::Rust)
}

/// Whether a tree-sitter grammar reads the file's names: Python, Go, Java or Ruby.
fn is_tagged(file: &WorkspacePath) -> bool {
    tagged_grammar(file).is_some()
}

fn tagged_grammar(file: &WorkspacePath) -> Option<tagged::Grammar> {
    language::of(Path::new(file.as_str())).and_then(tagged::Grammar::of)
}

/// What a Java, Go or Ruby file could name in other files, or `None` when no grammar reads it or it
/// does not parse.
pub(crate) fn links_of(text: &str, file: &WorkspacePath) -> Option<Links> {
    tagged::links(text, tagged_grammar(file)?)
}

/// The bytes of a Python, Go, Java or Ruby file that no code reads: its comments, and the
/// docstrings of Python. `None`: no such grammar reads the file, or it does not parse.
pub(crate) fn prose(text: &str, file: &WorkspacePath) -> Option<Vec<std::ops::Range<usize>>> {
    match tagged_grammar(file)? {
        tagged::Grammar::Python => python::prose(text),
        grammar => tagged::comments(text, grammar),
    }
}

/// The bytes of the strings and comments of a Python, Go, Java or Ruby file. `None`: no such grammar
/// reads the file, or it does not parse.
pub(crate) fn quotes(text: &str, file: &WorkspacePath) -> Option<Vec<std::ops::Range<usize>>> {
    tagged::quotes(text, tagged_grammar(file)?)
}

/// What each reference of a Python, Go, Java or Ruby file does, as its grammar's tags query says,
/// by the byte where its name starts. `None`: no such grammar reads the file, or it does not parse.
pub(crate) fn tagged_usages(
    text: &str,
    file: &WorkspacePath,
) -> Option<std::collections::HashMap<usize, code_contract::Usage>> {
    let grammar = language::of(Path::new(file.as_str())).and_then(tagged::Grammar::of)?;
    tagged::usages(text, grammar)
}

/// Every identifier of a Python, Go, Java or Ruby file, as its grammar reads it.
pub(crate) fn tagged_identifiers(text: &str, file: &WorkspacePath) -> Option<Vec<usage::Identifier>> {
    let grammar = language::of(Path::new(file.as_str())).and_then(tagged::Grammar::of)?;
    tagged::identifiers(text, grammar)
}

/// The place that names each import of a Python, Go or Java file, where the owner of the
/// language resolves what it imports. `None`: no reader for the file's language, or it does not
/// parse.
pub(crate) fn import_places(text: &str, file: &WorkspacePath) -> Option<Vec<std::ops::Range<usize>>> {
    match tagged_grammar(file)? {
        tagged::Grammar::Python => python::import_modules(text),
        grammar => tagged::import_places(text, grammar),
    }
}

pub(crate) use tagged::{numbers_the_next as go_numbers_the_next, unnamed_effects as go_unnamed_effects};

/// The parser used for declarations of a language without a provider profile.
pub(crate) fn syntax_only_origin(language: LanguageName) -> Option<Origin> {
    let (name, version) = match language {
        LanguageName::Python => ("tree-sitter-python", "0.25.0"),
        LanguageName::Bash => ("tree-sitter-bash", "0.25.1"),
        language => tagged::Grammar::of(language)?.program(),
    };
    Some(Origin { source: EvidenceSource::Syntax, program: Provider { name: name.to_owned(), version: version.to_owned() } })
}

/// One place that declares the name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Declared {
    pub start: usize,
    pub end: usize,
    /// Two places with one value declare one symbol: the overloads of a function, the halves
    /// of a merged interface, a getter with its setter.
    pub symbol: Symbol,
}

/// Which symbol a place declares, inside one file.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum Symbol {
    /// A name that a scope binds: a function, a class, a variable, a parameter, a type, an
    /// enum or a namespace.
    Bound { scope: u32 },
    /// A member of a class, an interface, an enum or a type alias. The static side of a class
    /// is another holder than its instances.
    Member { holder: u32, is_static: bool },
}

/// The symbol of a name that the module scope of a TypeScript file binds: the reader enters that
/// scope first.
pub(crate) const MODULE_LEVEL: Symbol = Symbol::Bound { scope: 0 };

/// The declarations of a name in a file, as the reader of the file's language finds them: Oxc for
/// TypeScript, the Rust parser, and each other language's outline. `None` when the text does not
/// parse.
pub(crate) fn declarations_in(
    language: crate::provider::Language,
    text: &str,
    file: &WorkspacePath,
    name: &[String],
) -> Option<Vec<Declared>> {
    use crate::provider::Language;
    match language {
        Language::TypeScript => declarations(text, file, name),
        Language::Rust => rust::declarations(text, name),
        Language::Python | Language::Go | Language::Ruby => outline::outline(text, file).map(|outline| outline.declared(name)),
        Language::Java => outline::outline(text, file).map(|outline| each_apart(outline.declared(name))),
    }
}

/// In Java no two declarations are one symbol: two methods of one name are overloads, each with
/// its own callers, so a line selects one of them and a name alone selects none.
fn each_apart(declared: Vec<Declared>) -> Vec<Declared> {
    declared
        .into_iter()
        .zip(0..)
        .map(|(declared, scope)| Declared { symbol: Symbol::Bound { scope }, ..declared })
        .collect()
}

/// Every place of the file that declares `name`, in the order of position. `None`: the file
/// could not be parsed.
///
/// The last part of the name is what is declared; the parts before it name its holders from
/// the outside inwards (`Mailer.send`, `Api.Mailer.send`). A name of one part matches a
/// binding at any depth and a member of any holder. An import and a type parameter are not
/// declared in the file that names them, so neither is a place.
pub(crate) fn declarations(text: &str, file: &WorkspacePath, name: &[String]) -> Option<Vec<Declared>> {
    let (wanted, holders) = name.split_last()?;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, text, source_type(file)).parse();
    if parsed.fatal_error {
        return None;
    }
    let mut found = Declarations::of(&parsed.program, wanted, holders);
    found.sort_by_key(|declared| declared.start);
    Some(found)
}

/// A script with the record of its imports and exports.
pub(crate) struct Module<'a> {
    pub program: Program<'a>,
    pub record: ModuleRecord<'a>,
    /// Whether the parser reported nothing.
    pub clean: bool,
}

/// Parses a script with its module record, which Oxc builds only on request. `None`: the parser
/// gave up, so nothing of the file is known.
pub(crate) fn module<'a>(allocator: &'a Allocator, text: &'a str, source_type: SourceType) -> Option<Module<'a>> {
    let parsed = Parser::new(allocator, text, source_type)
        .with_options(ParseOptions { build_module_record: true, ..ParseOptions::default() })
        .parse();
    let record = parsed.module_record.filter(|_| !parsed.fatal_error)?;
    Some(Module { program: parsed.program, record, clean: parsed.diagnostics.is_empty() })
}

/// What one candidate file says about a name.
#[derive(Default)]
pub(crate) struct NameInFile {
    /// Where each identifier of code that is spelled as the name starts. An occurrence of the
    /// name that starts at another byte is in a comment or in a string.
    pub code: HashSet<usize>,
    /// Source ranges whose decoded identifier differs in length from its spelling.
    pub escaped: Vec<std::ops::Range<usize>>,
    /// Each binding that takes the property with the name out of an object.
    pub bindings: Vec<PropertyBinding>,
    /// Where the file declares a symbol with the name: a binding or a member, of any holder.
    /// A binding that takes the property with the name out of an object is not here; it is in
    /// `bindings`, because it is a use of that property first.
    pub declares: HashSet<usize>,
    /// Static module bindings that import or re-export this name.
    pub imports: Vec<NamedImport>,
}

/// The module specifier and the names bound by one import or re-export.
#[derive(Clone)]
pub(crate) struct NamedImport {
    pub specifier: String,
    /// The first byte inside the quotes of the module specifier.
    pub source: usize,
    /// The first byte after the module specifier and before its closing quote.
    pub end: usize,
    /// Where the imported and local or exported names start.
    pub names: [usize; 2],
    /// Whether the request re-exports every name without spelling one in this file.
    pub star: bool,
}

/// A local name that holds a property: `const { name } = x` and `const { name: other } = x`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PropertyBinding {
    /// Where the name of the property starts.
    pub key: usize,
    /// The bytes of the local name: `name` in the first form, `other` in the second.
    pub start: usize,
    pub end: usize,
}

/// The byte of an offset that oxc gives as a `u32`. Each platform of this workspace has a 64-bit
/// `usize`, so the conversion is exact; on a smaller one the place would be past every text.
fn byte(offset: u32) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

/// The language of a file, as the parser reads it from the name of the file.
pub(crate) fn source_type(file: &WorkspacePath) -> SourceType {
    script_type(file.as_str()).unwrap_or_else(SourceType::ts)
}

/// The language of a path that names a script, or `None` for another file. A JavaScript file may
/// hold JSX whatever its extension, as TypeScript reads it; oxc allows it in `.jsx` alone.
pub(crate) fn script_type(path: &str) -> Option<SourceType> {
    let named = SourceType::from_path(path).ok()?;
    Some(if named.is_javascript() {
        named.with_jsx(true)
    } else {
        named
    })
}
