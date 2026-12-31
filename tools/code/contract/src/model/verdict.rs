use super::line_text::LineText;
use super::symbol::SymbolName;
use super::workspace::Span;
use crate::operations::show::Lines;
use crate::operations::show::SymbolKind;
use serde::{Deserialize, Serialize};
use specta::Type;

/// The declaration that holds a place.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Holder {
    pub name: SymbolName,
    pub kind: SymbolKind,
    pub lines: Lines,
}

/// An occurrence of the name, or of a local alias of it, that is not a reference.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OtherOccurrence {
    pub span: Span,
    pub verdict: Verdict,
    pub line_text: LineText,
}

/// What the compiler says about an occurrence that is not a reference. An occurrence that is a
/// reference is in the list of references, so this type has no value for it.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Verdict {
    /// The occurrence is a declaration of the symbol itself.
    Declaration {},
    /// The occurrence declares another symbol that the compiler ties to this one through an
    /// implementation or an override: it implements or overrides the symbol, the symbol
    /// implements or overrides it, or both implement or override one same member. It is not a
    /// use of the symbol, and a change of the symbol can break it.
    RelatedDeclaration {},
    /// The occurrence is another symbol with the same name.
    OtherSymbol {
        /// Where that other symbol is declared. Left out: it is declared outside the workspace.
        declared_at: Option<Span>,
    },
    /// The occurrence is not code that the compiler resolves: it is in a comment or in a string.
    NotCode {},
}

/// A kind of use that no answer of Code Belt claims to cover. Every answer lists its limits.
#[derive(Clone, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    /// Native workspace actions with no declaration association are not linked to symbols.
    UnlocatedRunnablesNotLinked,
    /// A member that is reached by a name computed when the program runs: `counter[key]()`.
    ComputedPropertyName,
    /// A name that the program builds from parts of text.
    NameBuiltFromStrings,
    /// A use in code outside this workspace, for example in a repository that installs this one.
    ConsumerOutsideTheWorkspace,
    /// A use from a language that this answer did not examine.
    OtherLanguage,
    /// A use in a file that Git ignores, when the language provider does not report that file.
    /// Code Belt examines such a file only when the provider names a reference in it: a generated
    /// file that a project includes is examined, and build output is not.
    FileIgnoredByGit,
    /// A call whose destination depends on the type or value at run time.
    DynamicDispatch,
    /// A use that looks up a name in a registry by text.
    StringKeyedRegistry,
    /// A dependency supplied through a token rather than a type or direct reference.
    InjectionByToken,
    /// Injection styles other than `NestJS` decorators imported from `@nestjs/common`.
    OtherInjectionStyles,
    /// Only the two Convex API module-map blocks are in this freshness profile.
    OtherGeneratedProjections,
    /// Code made by expanding a macro.
    MacroBody,
    /// Embedded code for which no language provider gave meaning.
    EmbeddedLanguageWithoutProvider,
    /// A file that the module graph does not place: Python, Go, Java and Ruby. `unused` judges
    /// its declarations, never the whole file; `can-delete` of the file judges it whole.
    FileOutsideTheModuleGraph,
    /// A framework reaches files by its conventions, and the convention source lists the entry
    /// points of each. It does not list the exports that a framework reads by name in other
    /// files, so an export outside those entry points can be used with no reference in the code.
    FrameworkExportsNotListed,
    /// The program that reads the conventions of frameworks is not installed, and the workspace
    /// declares no framework that Code Belt knows by itself. A use through another one is not named.
    FrameworkConventionsNotRead,
    /// A file of a private package is reached through the package's export map, which Fallow reads
    /// as used. Every consumer of a private package is in the workspace, so the native verdict
    /// stands. The limit names the package and the export-map pattern that keeps the file.
    RetainedByPackageExports { package: String, export: String },
    /// Fallow keeps a file as the default entry of the workspace, or as the main field of a package
    /// that is private or that no package.json owns. Nothing outside the workspace can import it, so
    /// the native verdict stands. The limit names the file and the Fallow source that keeps it.
    RetainedByEntry { file: String, source: String },
}
