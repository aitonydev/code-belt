# Generated from the contract of code-belt by ait-core. Do not edit; run cargo run --locked -p ait-test.
"""The typed client of `code-belt` for scripts. A call returns the complete answer; every other
ending raises an exception of `ait_runtime`."""

from __future__ import annotations

import dataclasses
import pathlib
import sys
import typing

sys.path.append(str(pathlib.Path(__file__).resolve().parents[2] / "src" / "python"))

from ait_runtime import (  # noqa: E402, F401
    CallError,
    Cancelled,
    ExpectationNotMet,
    Failed,
    Incomplete,
    Process,
    Refused,
    Tool,
    Unavailable,
    call,
)

_IDENTITY = "ait.contract/1:2419cd87998092e91b61896bee0db58e266affdf7f780298520818741d6e1413"
_EXIT_CODES = {"answered": [0,1], "cancelled": [130], "incomplete": [2], "protocol_error": [64], "refused": [3], "unavailable": [4]}


@dataclasses.dataclass(frozen=True, kw_only=True)
class BatchEditSwap:
    """Replaces an exact text of a file, of any language or none, at each of its places. The text
    must be there exactly `count` times, once when left out. An empty new text removes whole
    lines with their line ends. A file with CRLF line ends reads both texts with CRLF."""
    file: "WorkspacePath"
    new: str
    old: str
    count: typing.Optional["PositiveU32"] = None
    kind: typing.Literal["swap"] = "swap"


@dataclasses.dataclass(frozen=True, kw_only=True)
class BatchEditReplace:
    """Replaces one declaration, as `change replace` does."""
    target: "Selector"
    text: str
    kind: typing.Literal["replace"] = "replace"


@dataclasses.dataclass(frozen=True, kw_only=True)
class BatchEditInsertBefore:
    """Puts text on lines of its own before a declaration and its doc comment, at its indent."""
    target: "Selector"
    text: str
    kind: typing.Literal["insert_before"] = "insert_before"


@dataclasses.dataclass(frozen=True, kw_only=True)
class BatchEditInsertAfter:
    """Puts text on lines of its own after a declaration, at its indent."""
    target: "Selector"
    text: str
    kind: typing.Literal["insert_after"] = "insert_after"


@dataclasses.dataclass(frozen=True, kw_only=True)
class BatchEditCreate:
    """Creates a file that does not exist, with the folders it needs."""
    contents: str
    file: "WorkspacePath"
    kind: typing.Literal["create"] = "create"


@dataclasses.dataclass(frozen=True, kw_only=True)
class BatchEditDelete:
    """Deletes a file that the live `can-delete` answer says nothing depends on."""
    file: "WorkspacePath"
    kind: typing.Literal["delete"] = "delete"


BatchEdit = typing.Union["BatchEditSwap", "BatchEditReplace", "BatchEditInsertBefore", "BatchEditInsertAfter", "BatchEditCreate", "BatchEditDelete"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class CallChain:
    """The levels of a chain, from the target outwards. Level one is the target's own callers or
    callees, as the one-level answer gives them."""
    end: "ChainEnd"
    levels: typing.List["ChainLevel"]


CaptureName = str


@dataclasses.dataclass(frozen=True, kw_only=True)
class CaptureRequirement:
    """A capture of a pattern that must resolve to a module. A match whose capture resolves to
    another module is not a match; a capture that cannot be resolved is a gap."""
    capture: "CaptureName"
    module: "ModulePath"
    declaration: typing.Optional[bool] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChainEndExhausted:
    """No declaration of the last level has a caller or callee left to walk."""
    kind: typing.Literal["exhausted"] = "exhausted"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChainEndAtDepth:
    """The chain stopped at the requested depth, and its last level holds declarations that were
    not walked."""
    depth: "PositiveU32"
    kind: typing.Literal["at_depth"] = "at_depth"


ChainEnd = typing.Union["ChainEndExhausted", "ChainEndAtDepth"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChainLevel:
    """One level of a chain: the declarations that the question was asked of, and what they link to."""
    asked: typing.List["ChainNode"]
    depth: "PositiveU32"
    links: typing.List["ChainLink"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChainLink:
    """One caller or callee of a level, with the call sites that link it to the level before."""
    _WIRE: typing.ClassVar[dict] = {"from_": "from"}
    from_: typing.List["ChainNode"]
    node: "ChainNode"
    sites: typing.List["Span"]
    status: "LinkStatus"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChainNodeDeclaration:
    """A declaration of the workspace, by its name and the line of its declaration."""
    file: "WorkspacePath"
    line: "PositiveU32"
    name: "SymbolName"
    kind: typing.Literal["declaration"] = "declaration"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChainNodeModule:
    """A call at the top level of a file, which has no declaration to walk into. The key of the
    callers names it `<module>`."""
    file: "WorkspacePath"
    kind: typing.Literal["module"] = "module"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChainNodeExternal:
    """A callee that lies outside the workspace, which Code Belt does not inspect."""
    spelling: str
    kind: typing.Literal["external"] = "external"


ChainNode = typing.Union["ChainNodeDeclaration", "ChainNodeModule", "ChainNodeExternal"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeDelete:
    """Deletes a symbol or file only when live can-delete evidence has no dependents, and is complete
    or its gaps are accepted."""
    _WIRE: typing.ClassVar[dict] = {"accept_gaps": "acceptGaps"}
    target: "Selector"
    accept_gaps: typing.Optional[bool] = None
    apply: typing.Optional[bool] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeDone:
    """An applied change: the edits that the plan made, which paths changed, and how it verified."""
    _WIRE: typing.ClassVar[dict] = {"snapshot_after": "snapshotAfter", "snapshot_before": "snapshotBefore", "not_followed": "notFollowed", "rewrite_counts": "rewriteCounts"}
    applied: typing.List["WorkspacePath"]
    edits: typing.List["Edit"]
    provider: "Provider"
    recovery: "Recovery"
    snapshot_after: str
    snapshot_before: str
    unresolved: typing.List["WorkspacePath"]
    verification: "Verification"
    mentions: typing.Optional["Mentions"] = None
    not_followed: typing.Optional[typing.List["Gap"]] = None
    rewrite_counts: typing.Optional[typing.List["RewriteCount"]] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeIntentMove:
    _WIRE: typing.ClassVar[dict] = {"from_": "from", "accept_gaps": "acceptGaps"}
    from_: "WorkspacePath"
    to: "WorkspacePath"
    accept_gaps: typing.Optional[bool] = None
    kind: typing.Literal["move"] = "move"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeIntentRename:
    _WIRE: typing.ClassVar[dict] = {"new_name": "newName", "accept_gaps": "acceptGaps"}
    new_name: str
    target: "Selector"
    accept_gaps: typing.Optional[bool] = None
    kind: typing.Literal["rename"] = "rename"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeIntentReplace:
    target: "Selector"
    text: str
    kind: typing.Literal["replace"] = "replace"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeIntentBatch:
    edits: typing.List["BatchEdit"]
    kind: typing.Literal["batch"] = "batch"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeIntentDelete:
    _WIRE: typing.ClassVar[dict] = {"accept_gaps": "acceptGaps"}
    target: "Selector"
    accept_gaps: typing.Optional[bool] = None
    kind: typing.Literal["delete"] = "delete"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeIntentRewrite:
    pattern: "Pattern"
    replacement: str
    kind: typing.Literal["rewrite"] = "rewrite"
    rules: typing.Optional[typing.List["RewriteRule"]] = None
    scope: typing.Optional["WorkspacePath"] = None
    settle: typing.Optional[bool] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeIntentRewriteFile:
    file: "WorkspacePath"
    kind: typing.Literal["rewrite_file"] = "rewrite_file"
    scope: typing.Optional["WorkspacePath"] = None
    settle: typing.Optional[bool] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeIntentAction:
    action: str
    span: "Span"
    kind: typing.Literal["action"] = "action"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeIntentImports:
    file: "WorkspacePath"
    kind: typing.Literal["imports"] = "imports"


ChangeIntent = typing.Union["ChangeIntentMove", "ChangeIntentRename", "ChangeIntentReplace", "ChangeIntentBatch", "ChangeIntentDelete", "ChangeIntentRewrite", "ChangeIntentRewriteFile", "ChangeIntentAction", "ChangeIntentImports"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangePlan:
    """The edits of a change, in the order of file and position, on the files they were computed on."""
    _WIRE: typing.ClassVar[dict] = {"file_changes": "fileChanges", "not_followed": "notFollowed", "rewrite_counts": "rewriteCounts"}
    edits: typing.List["Edit"]
    file_changes: typing.List["FileChange"]
    files: typing.List["PlannedFile"]
    provider: "Provider"
    snapshot: str
    intent: typing.Optional["ChangeIntent"] = None
    mentions: typing.Optional["Mentions"] = None
    not_followed: typing.Optional[typing.List["Gap"]] = None
    rewrite_counts: typing.Optional[typing.List["RewriteCount"]] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class ChangeRename:
    """Asks for the rename of a symbol, everywhere the compiler resolves it."""
    _WIRE: typing.ClassVar[dict] = {"new_name": "newName", "accept_gaps": "acceptGaps"}
    new_name: str
    target: "Selector"
    accept_gaps: typing.Optional[bool] = None
    apply: typing.Optional[bool] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class CodeSymbol:
    declarations: typing.List["Declaration"]
    name: "SymbolName"


@dataclasses.dataclass(frozen=True, kw_only=True)
class CompilerRegistration:
    """A compiler registration declared in source. This is neither a text reference nor proof
    that the declaration is active in the selected build configuration."""
    attribute: "Span"
    conditional: bool
    declaration: "Span"
    kind: "CompilerRegistrationKind"
    origin: "Origin"


CompilerRegistrationKind = typing.Literal["global_allocator"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class ConsiderationReExport:
    """A file exports the symbol again: a rename must change the re-export, and its callers
    may reach the symbol through it."""
    at: "Span"
    kind: typing.Literal["re_export"] = "re_export"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ConsiderationAlias:
    """A file binds the symbol to a local name: a rename leaves that name as it is."""
    at: "Span"
    name: str
    kind: typing.Literal["alias"] = "alias"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ConsiderationGeneratedFile:
    """A generated file refers to the symbol: an edit there is lost when it is made again, so
    its generator must change."""
    file: "WorkspacePath"
    kind: typing.Literal["generated_file"] = "generated_file"


@dataclasses.dataclass(frozen=True, kw_only=True)
class ConsiderationSharedDeclaration:
    """The statement at `at` declares `names` together with the symbol, so a deletion of the whole
    statement takes them too: `can-delete` does not say yes, and `change delete` refuses."""
    at: "Span"
    names: typing.List[str]
    kind: typing.Literal["shared_declaration"] = "shared_declaration"


Consideration = typing.Union["ConsiderationReExport", "ConsiderationAlias", "ConsiderationGeneratedFile", "ConsiderationSharedDeclaration"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class Declaration:
    """A place where a symbol is introduced. Its span is the name, where it is declared."""
    _WIRE: typing.ClassVar[dict] = {"line_text": "lineText"}
    line_text: "LineText"
    span: "Span"


@dataclasses.dataclass(frozen=True, kw_only=True)
class DeclarationSources:
    """The evidence source for every fact in a declaration."""
    exported: "FactSource"
    kind: "FactSource"
    lines: "FactSource"
    name: "FactSource"
    signature: "FactSource"
    span: "FactSource"
    tags: "FactSource"
    detail: typing.Optional["FactSource"] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class DeclarationUse:
    """A use, from another file, of a declaration that the target file holds. A Go or Java file is
    reached through what it declares, never by its path, so these are its incoming uses."""
    _WIRE: typing.ClassVar[dict] = {"from_": "from"}
    declaration: "SymbolName"
    from_: "Span"


@dataclasses.dataclass(frozen=True, kw_only=True)
class Edit:
    """The replacement of an edit range of one source file by new text."""
    _WIRE: typing.ClassVar[dict] = {"new_text": "newText"}
    new_text: str
    span: "EditRange"


@dataclasses.dataclass(frozen=True, kw_only=True)
class EditRange:
    """The replacement range of one edit. An empty range inserts at its position."""
    end: "Position"
    file: "WorkspacePath"
    start: "Position"


@dataclasses.dataclass(frozen=True, kw_only=True)
class EffectedPlanned:
    """Nothing was changed; this is what `--apply` would do."""
    plan: "ChangePlan"
    effected: typing.Literal["planned"] = "planned"


@dataclasses.dataclass(frozen=True, kw_only=True)
class EffectedApplied:
    """The changes were made."""
    done: "ChangeDone"
    effected: typing.Literal["applied"] = "applied"


Effected = typing.Union["EffectedPlanned", "EffectedApplied"]


EvidenceSource = typing.Literal["syntax", "exact_syntax", "language_provider", "convention_source", "module_graph", "structural_matcher", "index"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class FactSourceSemantic:
    kind: typing.Literal["semantic"] = "semantic"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FactSourceSyntax:
    reason: "SyntaxReason"
    kind: typing.Literal["syntax"] = "syntax"


FactSource = typing.Union["FactSourceSemantic", "FactSourceSyntax"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileAnswer:
    """Incoming or outgoing evidence for the target, as selected by the operation."""
    _WIRE: typing.ClassVar[dict] = {"format_references": "formatReferences", "module_edges": "moduleEdges", "declaration_uses": "declarationUses", "framework_uses": "frameworkUses"}
    format_references: typing.List["FormatReference"]
    limits: typing.List["Limit"]
    module_edges: typing.List["ModuleEdge"]
    snapshot: "NonEmptyEvidenceText"
    target: "FileTarget"
    declaration_uses: typing.Optional[typing.List["DeclarationUse"]] = None
    framework_uses: typing.Optional[typing.List["FrameworkUse"]] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileChangeCreate:
    """Adds a new UTF-8 file with the requested permission bits."""
    contents: str
    file: "WorkspacePath"
    mode: "FileMode"
    kind: typing.Literal["create"] = "create"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileChangeDelete:
    """Removes an existing file after checking its live references."""
    file: "WorkspacePath"
    kind: typing.Literal["delete"] = "delete"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileChangeRename:
    """Renames an existing file to a path that must be absent."""
    _WIRE: typing.ClassVar[dict] = {"from_": "from"}
    from_: "WorkspacePath"
    to: "WorkspacePath"
    kind: typing.Literal["rename"] = "rename"


FileChange = typing.Union["FileChangeCreate", "FileChangeDelete", "FileChangeRename"]


FileMode = int


FileRole = typing.Literal["product", "test", "generated", "tooling"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileTargetFile:
    file: "WorkspacePath"
    kind: typing.Literal["file"] = "file"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileTargetAnchor:
    anchor: "NonEmptyEvidenceText"
    file: "WorkspacePath"
    kind: typing.Literal["anchor"] = "anchor"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileTargetCssCustomProperty:
    file: "WorkspacePath"
    name: "NonEmptyEvidenceText"
    kind: typing.Literal["css_custom_property"] = "css_custom_property"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileTargetCssClass:
    file: "WorkspacePath"
    name: "NonEmptyEvidenceText"
    kind: typing.Literal["css_class"] = "css_class"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileTargetCssId:
    file: "WorkspacePath"
    name: "NonEmptyEvidenceText"
    kind: typing.Literal["css_id"] = "css_id"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileTargetCssKeyframes:
    file: "WorkspacePath"
    name: "NonEmptyEvidenceText"
    kind: typing.Literal["css_keyframes"] = "css_keyframes"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileTargetSqlTable:
    file: "WorkspacePath"
    name: "NonEmptyEvidenceText"
    kind: typing.Literal["sql_table"] = "sql_table"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FileTargetSqlColumn:
    file: "WorkspacePath"
    name: "NonEmptyEvidenceText"
    table: "NonEmptyEvidenceText"
    kind: typing.Literal["sql_column"] = "sql_column"


FileTarget = typing.Union["FileTargetFile", "FileTargetAnchor", "FileTargetCssCustomProperty", "FileTargetCssClass", "FileTargetCssId", "FileTargetCssKeyframes", "FileTargetSqlTable", "FileTargetSqlColumn"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class FormatReference:
    """A use that a format resolves to a workspace file or a name in it."""
    _WIRE: typing.ClassVar[dict] = {"from_": "from"}
    from_: "Span"
    origin: "Origin"
    to: "FileTarget"


@dataclasses.dataclass(frozen=True, kw_only=True)
class FrameworkUse:
    """A file that a framework uses by its conventions, with no reference to it in the code: an
    Expo route, a Next.js page, a Convex function. The origin names the convention source and
    the version of the program that reported it."""
    file: "WorkspacePath"
    framework: str
    origin: "Origin"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapUnreadableFile:
    """A source file of the workspace could not be read, so the answer cannot say whether it
    holds an occurrence."""
    file: "WorkspacePath"
    reason: str
    kind: typing.Literal["unreadable_file"] = "unreadable_file"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapUnreadableFolder:
    """A folder of the workspace could not be read, so the answer cannot say which source files
    it holds."""
    folder: "WorkspacePath"
    reason: str
    kind: typing.Literal["unreadable_folder"] = "unreadable_folder"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapScanInterrupted:
    """The scan of the workspace's source files stopped before every file was read, because a
    reader panicked while it held the scan state. Nothing the scan read is used."""
    reason: str
    kind: typing.Literal["scan_interrupted"] = "scan_interrupted"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapNoVerdict:
    """The reader gave no verdict for occurrences in this file."""
    _WIRE: typing.ClassVar[dict] = {"missing_target": "missingTarget"}
    at: typing.List["Position"]
    file: "WorkspacePath"
    reason: str
    kind: typing.Literal["no_verdict"] = "no_verdict"
    missing_target: typing.Optional["FileTarget"] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapMethodsDisagree:
    """The provider's list of references and its verdict at each occurrence are two answers to
    one question. They disagree about occurrences in this file."""
    at: typing.List["Position"]
    file: "WorkspacePath"
    kind: typing.Literal["methods_disagree"] = "methods_disagree"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapUnownedFile:
    """A standalone check ran, but no project supplies this file's intended compiler options."""
    file: "WorkspacePath"
    kind: typing.Literal["unowned_file"] = "unowned_file"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapProviderNotReady:
    """The provider had not finished loading the workspace, so it was asked nothing about the
    occurrences in this file: an answer that loading could still change is no verdict."""
    at: typing.List["Position"]
    file: "WorkspacePath"
    reason: str
    kind: typing.Literal["provider_not_ready"] = "provider_not_ready"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapSourcesDisagree:
    """Two evidence sources gave conflicting answers at these positions."""
    at: typing.List["Position"]
    file: "WorkspacePath"
    first: "Origin"
    second: "Origin"
    kind: typing.Literal["sources_disagree"] = "sources_disagree"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapUnparsedFile:
    """The parser could not recover enough of the file to examine it."""
    file: "WorkspacePath"
    origin: "Origin"
    kind: typing.Literal["unparsed_file"] = "unparsed_file"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapEvidenceSourceUnavailable:
    """A required program could not provide evidence."""
    install: str
    program: str
    source: "EvidenceSource"
    kind: typing.Literal["evidence_source_unavailable"] = "evidence_source_unavailable"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapUnresolvedImport:
    """A module specifier could not be resolved."""
    at: typing.List["Position"]
    file: "WorkspacePath"
    specifier: str
    kind: typing.Literal["unresolved_import"] = "unresolved_import"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapUnknownSqlDialect:
    file: "WorkspacePath"
    dialect: typing.Optional["NonEmptyEvidenceText"] = None
    kind: typing.Literal["unknown_sql_dialect"] = "unknown_sql_dialect"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapSnippetNotRead:
    """A part of a snippet that `show` does not read. A snippet has no file, so the part is named
    by its lines."""
    lines: "Lines"
    reason: str
    kind: typing.Literal["snippet_not_read"] = "snippet_not_read"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapCapabilityUnavailable:
    """A language provider does not offer a capability that the question asks of it, so the
    question was not sent to it."""
    capability: str
    provider: str
    reason: str
    kind: typing.Literal["capability_unavailable"] = "capability_unavailable"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapDefinitionNotPlaced:
    """The provider gave a definition at a place of this file that Code Belt cannot name as a
    declaration: the place holds no identifier of code, or it is an import binding that the
    provider stopped at."""
    file: "WorkspacePath"
    reason: str
    kind: typing.Literal["definition_not_placed"] = "definition_not_placed"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapHierarchyNotPlaced:
    """A type of a hierarchy is not placed at its name: its file lies outside the workspace (no
    file is named), or its text does not hold the name at the place the provider gave."""
    reason: str
    file: typing.Optional["WorkspacePath"] = None
    kind: typing.Literal["hierarchy_not_placed"] = "hierarchy_not_placed"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapUnreadLanguage:
    """A file in a language that no provider reads holds the name the question asks about, so it
    may hold a reference that Code Belt does not examine. Nothing is claimed about its places."""
    file: "WorkspacePath"
    language: str
    kind: typing.Literal["unread_language"] = "unread_language"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapPublicPackageExport:
    """Fallow keeps an export of a package that may be published, through the package's export map or
    as its default entry. An importer outside the workspace may use it, so the workspace alone
    cannot say the export is unused. The answer is incomplete at these places, and never a yes."""
    at: typing.List["Position"]
    export: str
    file: "WorkspacePath"
    package: str
    kind: typing.Literal["public_package_export"] = "public_package_export"


@dataclasses.dataclass(frozen=True, kw_only=True)
class GapChainStep:
    """A step of a call chain whose question was not answered in full. The chain names the
    declaration that the step asked, and the gaps of the step are gaps of the chain too."""
    depth: "PositiveU32"
    file: "WorkspacePath"
    line: "PositiveU32"
    name: "SymbolName"
    reason: str
    kind: typing.Literal["chain_step"] = "chain_step"


Gap = typing.Union["GapUnreadableFile", "GapUnreadableFolder", "GapScanInterrupted", "GapNoVerdict", "GapMethodsDisagree", "GapUnownedFile", "GapProviderNotReady", "GapSourcesDisagree", "GapUnparsedFile", "GapEvidenceSourceUnavailable", "GapUnresolvedImport", "GapUnknownSqlDialect", "GapSnippetNotRead", "GapCapabilityUnavailable", "GapDefinitionNotPlaced", "GapHierarchyNotPlaced", "GapUnreadLanguage", "GapPublicPackageExport", "GapChainStep"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class Holder:
    """The declaration that holds a place."""
    kind: "SymbolKind"
    lines: "Lines"
    name: "SymbolName"


LanguageName = typing.Literal["typescript", "javascript", "rust", "python", "go", "java", "ruby", "bash", "html", "css", "sql", "json", "yaml", "markdown"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class Limit16RetainedByPackageExports:
    export: str
    package: str


@dataclasses.dataclass(frozen=True, kw_only=True)
class Limit16:
    """A file of a private package is reached through the package's export map, which Fallow reads
    as used. Every consumer of a private package is in the workspace, so the native verdict
    stands. The limit names the package and the export-map pattern that keeps the file."""
    retained_by_package_exports: "Limit16RetainedByPackageExports"


@dataclasses.dataclass(frozen=True, kw_only=True)
class Limit17RetainedByEntry:
    file: str
    source: str


@dataclasses.dataclass(frozen=True, kw_only=True)
class Limit17:
    """Fallow keeps a file as the default entry of the workspace, or as the main field of a package
    that is private or that no package.json owns. Nothing outside the workspace can import it, so
    the native verdict stands. The limit names the file and the Fallow source that keeps it."""
    retained_by_entry: "Limit17RetainedByEntry"


Limit = typing.Union[typing.Literal["unlocated_runnables_not_linked"], typing.Literal["computed_property_name"], typing.Literal["name_built_from_strings"], typing.Literal["consumer_outside_the_workspace"], typing.Literal["other_language"], typing.Literal["file_ignored_by_git"], typing.Literal["dynamic_dispatch"], typing.Literal["string_keyed_registry"], typing.Literal["injection_by_token"], typing.Literal["other_injection_styles"], typing.Literal["other_generated_projections"], typing.Literal["macro_body"], typing.Literal["embedded_language_without_provider"], typing.Literal["file_outside_the_module_graph"], typing.Literal["framework_exports_not_listed"], typing.Literal["framework_conventions_not_read"], "Limit16", "Limit17"]


LineText = str


@dataclasses.dataclass(frozen=True, kw_only=True)
class Lines:
    """The first and the last line of a declaration, both included."""
    first: "PositiveU32"
    last: "PositiveU32"


@dataclasses.dataclass(frozen=True, kw_only=True)
class LinkStatusWalk:
    """A declaration that the next level asks, unless the chain stops at its depth."""
    kind: typing.Literal["walk"] = "walk"


@dataclasses.dataclass(frozen=True, kw_only=True)
class LinkStatusCycle:
    """A declaration that the chain already holds, at an earlier level or as the target. It is
    marked, and not walked again."""
    kind: typing.Literal["cycle"] = "cycle"


@dataclasses.dataclass(frozen=True, kw_only=True)
class LinkStatusLeaf:
    """A module or a callee outside the workspace: there is nothing to walk into."""
    kind: typing.Literal["leaf"] = "leaf"


LinkStatus = typing.Union["LinkStatusWalk", "LinkStatusCycle", "LinkStatusLeaf"]


ListExpectation = typing.Literal["none"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class MentioningFile:
    """The lines of one file that spell a name, each once and in order."""
    file: "WorkspacePath"
    lines: typing.List[int]


@dataclasses.dataclass(frozen=True, kw_only=True)
class MentionsListed:
    """Every one of them, by file."""
    files: typing.List["MentioningFile"]
    kind: typing.Literal["listed"] = "listed"


@dataclasses.dataclass(frozen=True, kw_only=True)
class MentionsCounted:
    """How many there are, for a name so common that a list of them would tell nothing."""
    lines: int
    kind: typing.Literal["counted"] = "counted"


Mentions = typing.Union["MentionsListed", "MentionsCounted"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class ModuleEdge:
    """An import from one workspace file to another."""
    _WIRE: typing.ClassVar[dict] = {"from_": "from"}
    from_: "Span"
    kind: "ModuleEdgeKind"
    origin: "Origin"
    to: "WorkspacePath"


ModuleEdgeKind = typing.Literal["import", "re_export", "dynamic_import", "type_only", "launch"]


ModulePath = str


@dataclasses.dataclass(frozen=True, kw_only=True)
class Next:
    """Execute `command` in the same workspace, writing `request` as JSON to its standard input."""
    command: typing.List[str]
    gap: str
    request: "Show"


NonEmptyEvidenceText = str


@dataclasses.dataclass(frozen=True, kw_only=True)
class Origin:
    """The source and the versioned program that produced one fact."""
    program: "Provider"
    source: "EvidenceSource"


@dataclasses.dataclass(frozen=True, kw_only=True)
class OtherOccurrence:
    """An occurrence of the name, or of a local alias of it, that is not a reference."""
    _WIRE: typing.ClassVar[dict] = {"line_text": "lineText"}
    line_text: "LineText"
    span: "Span"
    verdict: "Verdict"


@dataclasses.dataclass(frozen=True, kw_only=True)
class OutgoingReference:
    """One reference with the targets returned by the compiler. Repeated calls remain distinct."""
    reference: "Reference"
    spelling: str
    targets: typing.List["UsedSymbol"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class Pattern:
    """One structural pattern in one language. Its text names each capture as a metavariable, and
    every requirement names a capture that the text holds. Construction refuses both faults."""
    language: "LanguageName"
    requires: typing.List["CaptureRequirement"]
    text: str
    selector: typing.Optional[str] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class PlannedFile:
    """An existing file that a plan reads or edits, with the digest of its bytes at preview time. The
    digest is the BLAKE3 hash of the file's bytes, in lowercase hexadecimal."""
    digest: str
    file: "WorkspacePath"


@dataclasses.dataclass(frozen=True, kw_only=True)
class Position:
    """One place in a source file. Lines and columns start at 1. A column counts characters
    (Unicode scalar values), and not bytes and not UTF-16 units."""
    column: "PositiveU32"
    line: "PositiveU32"


PositiveU32 = int


@dataclasses.dataclass(frozen=True, kw_only=True)
class Provider:
    """The identity of a program that provides evidence."""
    name: "NonEmptyEvidenceText"
    version: "NonEmptyEvidenceText"


@dataclasses.dataclass(frozen=True, kw_only=True)
class Recovery:
    """The receipt of the bytes that a change replaced, by its identifier in the receipts folder of
    the caller's state. It names no path on this machine."""
    receipt: str


@dataclasses.dataclass(frozen=True, kw_only=True)
class Reference:
    """A place in a source file that the compiler resolves to the symbol. Its holder is the
    declaration of its file that holds it, the innermost one; left out, it is at the top level
    of its file."""
    _WIRE: typing.ClassVar[dict] = {"line_text": "lineText"}
    line_text: "LineText"
    role: "FileRole"
    span: "Span"
    usage: "Usage"
    alias: typing.Optional[str] = None
    holder: typing.Optional["Holder"] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class Refs:
    """Asks what refers to a symbol.

    One member of the population is one occurrence of the symbol's name, or of a local alias of
    it, in a source file of the workspace. With `usage`, only the occurrences of that usage are
    members. With `depth` above one, the answer walks the callers of the symbol, outwards, for that
    many levels; it needs the usage `call`."""
    target: "Selector"
    depth: typing.Optional["PositiveU32"] = None
    expect: typing.Optional["ListExpectation"] = None
    usage: typing.Optional["Usage"] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class RefsAnswer:
    """What refers to the symbol, and every other occurrence of its name with the reason why it is
    not a reference.

    Each member of the population that has a verdict is in exactly one of two lists: `references`
    or `others`. A member without a verdict is named by an evidence gap of the outcome. Every
    list is in the order of file and position."""
    _WIRE: typing.ClassVar[dict] = {"framework_uses": "frameworkUses", "take_care": "takeCare", "compiler_registrations": "compilerRegistrations", "unfiltered_dependency": "unfilteredDependency"}
    framework_uses: typing.List["FrameworkUse"]
    implementations: typing.List["Declaration"]
    limits: typing.List["Limit"]
    next: "Next"
    others: typing.List["OtherOccurrence"]
    provider: "Provider"
    references: typing.List["Reference"]
    shown: typing.List["ShownDeclaration"]
    snapshot: str
    symbol: "CodeSymbol"
    take_care: typing.List["Consideration"]
    chain: typing.Optional["CallChain"] = None
    compiler_registrations: typing.Optional[typing.List["CompilerRegistration"]] = None
    runnables: typing.Optional[typing.List["Runnable"]] = None
    unfiltered_dependency: typing.Optional["Span"] = None


RefsValue = typing.Union["RefsAnswer", "FileAnswer"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class RewriteCount:
    """The effective replacements of one rewrite rule, accumulated across settling passes."""
    files: typing.List["WorkspacePath"]
    replacements: int
    rule: int


@dataclasses.dataclass(frozen=True, kw_only=True)
class RewriteRule:
    """A rewrite: each match of the pattern becomes the replacement text, with each `$NAME` of it
    replaced by the text the capture matched. The replacement can use only the pattern's captures."""
    pattern: "Pattern"
    replacement: str
    unless: typing.Optional[typing.List["Pattern"]] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class Runnable:
    """A runnable associated with this declaration: reported by a native provider in its admitted
    project view, or read from syntax where the language's toolchain runs it. The origin says which.
    It is not a claim that the command ran or every cfg is active.
    Suggested arguments and environment are not part of this projection."""
    declaration: "Span"
    kind: "RunnableKind"
    label: "LineText"
    origin: "Origin"


RunnableKind = typing.Literal["cargo", "shell", "go", "java"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class SelectorSymbol:
    """A symbol, by its name in the file that declares it. A person writes `src/mail.ts#Mailer.send`."""
    file: "WorkspacePath"
    name: "SymbolName"
    kind: typing.Literal["symbol"] = "symbol"
    line: typing.Optional["PositiveU32"] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class SelectorPlace:
    """One position in a file, such as `src/mail.ts:12:9`."""
    at: "Position"
    file: "WorkspacePath"
    kind: typing.Literal["place"] = "place"


@dataclasses.dataclass(frozen=True, kw_only=True)
class SelectorFile:
    """A whole file."""
    file: "WorkspacePath"
    kind: typing.Literal["file"] = "file"


@dataclasses.dataclass(frozen=True, kw_only=True)
class SelectorAnchor:
    """An anchor in a document, such as `docs/plan.md#sessions`."""
    anchor: str
    file: "WorkspacePath"
    kind: typing.Literal["anchor"] = "anchor"


@dataclasses.dataclass(frozen=True, kw_only=True)
class SelectorSpan:
    """A range of lines in a file, with both endpoints included."""
    file: "WorkspacePath"
    first: "PositiveU32"
    last: "PositiveU32"
    kind: typing.Literal["span"] = "span"


@dataclasses.dataclass(frozen=True, kw_only=True)
class SelectorFolder:
    """A folder within the workspace."""
    folder: "WorkspacePath"
    kind: typing.Literal["folder"] = "folder"


@dataclasses.dataclass(frozen=True, kw_only=True)
class SelectorSnippet:
    """Source supplied by the caller in the language that this names. `show` admits the name to a
    [`LanguageName`], and refuses a name that Code Belt does not read."""
    language: str
    kind: typing.Literal["snippet"] = "snippet"


Selector = typing.Union["SelectorSymbol", "SelectorPlace", "SelectorFile", "SelectorAnchor", "SelectorSpan", "SelectorFolder", "SelectorSnippet"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class Show:
    """Asks what a symbol is, what a file or a folder holds, or what a snippet of source holds.

    The target is a symbol, which is named in the file that declares it; a file, whose outline is
    given, or the outline of a folder when the path names a folder; a folder; or a snippet, which is
    the source in `text` in the language that the target names. `text` is given with a snippet and
    with no other target. Any other target is refused by name. The population is the one file, the
    one folder or the one snippet: it is read, or the request is refused."""
    _WIRE: typing.ClassVar[dict] = {"after_file": "afterFile", "after_line": "afterLine"}
    target: "Selector"
    after_file: typing.Optional["WorkspacePath"] = None
    after_line: typing.Optional["PositiveU32"] = None
    budget: typing.Optional["PositiveU32"] = None
    continuation: typing.Optional[str] = None
    hierarchy: typing.Optional[bool] = None
    text: typing.Optional[str] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class ShownDeclaration:
    """One declaration of a symbol, with what the syntax tree says about it. Its span is the name,
    where it is declared; its lines are those of the whole declaration, its body included."""
    exported: bool
    kind: "SymbolKind"
    lines: "Lines"
    signature: "LineText"
    span: "Span"
    detail: typing.Optional[str] = None
    sources: typing.Optional["DeclarationSources"] = None
    tags: typing.Optional[typing.List[str]] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class Span:
    end: "Position"
    file: "WorkspacePath"
    start: "Position"


SymbolKind = typing.Literal["function", "class", "struct", "trait", "implementation", "interface", "enum", "type_alias", "namespace", "variable", "method", "property", "getter", "setter", "enum_member", "local", "anchor", "element", "selector", "custom_property", "keyframes", "id", "key", "heading", "table", "column", "index"]


SymbolName = typing.List[str]


SyntaxReason = typing.Literal["file_outside_loaded_project", "semantic_provider_not_ready", "semantic_response_omits_fact"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class Unused:
    """Asks which declarations and files in a scope nothing in the workspace reaches.

    The population counts examined source files in the scope. Within those files, Code Belt judges
    top-level TypeScript declarations and Rust items, including inline modules and items in an
    `impl` of a type itself."""
    expect: typing.Optional["ListExpectation"] = None
    scope: typing.Optional["WorkspacePath"] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class UnusedAnswer:
    """Confirmed unused declarations and files, with undecided inputs retained as named gaps."""
    _WIRE: typing.ClassVar[dict] = {"framework_uses": "frameworkUses", "unused_files": "unusedFiles", "compiler_registrations": "compilerRegistrations"}
    framework_uses: typing.List["FrameworkUse"]
    limits: typing.List["Limit"]
    providers: typing.List["Provider"]
    snapshot: str
    unused: typing.List["UnusedDeclaration"]
    unused_files: typing.List["UnusedFile"]
    compiler_registrations: typing.Optional[typing.List["CompilerRegistration"]] = None
    runnables: typing.Optional[typing.List["Runnable"]] = None
    undecided: typing.Optional[typing.List["UnusedDeclaration"]] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class UnusedDeclaration:
    """One declaration that nothing refers to."""
    declaration: "Declaration"
    name: "SymbolName"


@dataclasses.dataclass(frozen=True, kw_only=True)
class UnusedFile:
    """One file that no admitted dependency or execution entry reaches."""
    file: "WorkspacePath"
    origin: "Origin"


Usage = typing.Literal["import", "import_under_another_name", "alias_binding", "re_export", "export", "call", "construct", "type", "other"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class UsedSymbolWorkspace:
    symbol: "CodeSymbol"
    kind: typing.Literal["workspace"] = "workspace"


@dataclasses.dataclass(frozen=True, kw_only=True)
class UsedSymbolWorkspaceTarget:
    """The exact admitted native target, without a fabricated symbol name or declaration."""
    range: "EditRange"
    kind: typing.Literal["workspace_target"] = "workspace_target"


@dataclasses.dataclass(frozen=True, kw_only=True)
class UsedSymbolExternal:
    kind: typing.Literal["external"] = "external"


UsedSymbol = typing.Union["UsedSymbolWorkspace", "UsedSymbolWorkspaceTarget", "UsedSymbolExternal"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class Uses:
    """Each identifier inside the selected declarations is resolved, including nested bodies. With
    `depth` above one, the answer walks the callees of the symbol, outwards, for that many levels;
    it needs the usage `call`."""
    target: "Selector"
    depth: typing.Optional["PositiveU32"] = None
    expect: typing.Optional["ListExpectation"] = None
    usage: typing.Optional["Usage"] = None


@dataclasses.dataclass(frozen=True, kw_only=True)
class UsesAnswer:
    _WIRE: typing.ClassVar[dict] = {"not_references": "notReferences"}
    limits: typing.List["Limit"]
    next: "Next"
    not_references: typing.List["Span"]
    provider: "Provider"
    shown: typing.List["ShownDeclaration"]
    snapshot: str
    symbol: "CodeSymbol"
    uses: typing.List["OutgoingReference"]
    chain: typing.Optional["CallChain"] = None


UsesValue = typing.Union["UsesAnswer", "FileAnswer"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class VerdictDeclaration:
    """The occurrence is a declaration of the symbol itself."""
    kind: typing.Literal["declaration"] = "declaration"


@dataclasses.dataclass(frozen=True, kw_only=True)
class VerdictRelatedDeclaration:
    """The occurrence declares another symbol that the compiler ties to this one through an
    implementation or an override: it implements or overrides the symbol, the symbol
    implements or overrides it, or both implement or override one same member. It is not a
    use of the symbol, and a change of the symbol can break it."""
    kind: typing.Literal["related_declaration"] = "related_declaration"


@dataclasses.dataclass(frozen=True, kw_only=True)
class VerdictOtherSymbol:
    """The occurrence is another symbol with the same name."""
    _WIRE: typing.ClassVar[dict] = {"declared_at": "declaredAt"}
    declared_at: typing.Optional["Span"] = None
    kind: typing.Literal["other_symbol"] = "other_symbol"


@dataclasses.dataclass(frozen=True, kw_only=True)
class VerdictNotCode:
    """The occurrence is not code that the compiler resolves: it is in a comment or in a string."""
    kind: typing.Literal["not_code"] = "not_code"


Verdict = typing.Union["VerdictDeclaration", "VerdictRelatedDeclaration", "VerdictOtherSymbol", "VerdictNotCode"]


@dataclasses.dataclass(frozen=True, kw_only=True)
class VerificationPassed:
    """The check passed, and the paths still held their planned states when read back."""
    by: str
    existing: typing.Optional[str] = None
    kind: typing.Literal["passed"] = "passed"


@dataclasses.dataclass(frozen=True, kw_only=True)
class VerificationFailed:
    """The check ran and failed. The file transitions stay in place."""
    by: str
    output: str
    kind: typing.Literal["failed"] = "failed"


@dataclasses.dataclass(frozen=True, kw_only=True)
class VerificationStale:
    """The check passed, but the paths no longer held their planned states at readback."""
    by: str
    kind: typing.Literal["stale"] = "stale"


@dataclasses.dataclass(frozen=True, kw_only=True)
class VerificationNotRun:
    """The check did not run to an answer, because the writes were incomplete or the check
    could not start or was stopped."""
    reason: str
    kind: typing.Literal["not_run"] = "not_run"


Verification = typing.Union["VerificationPassed", "VerificationFailed", "VerificationStale", "VerificationNotRun"]


WorkspacePath = str


class CodeBelt:
    """`code-belt` in the folder `cwd`. `binary` names another executable, `timeout` is in seconds."""

    def __init__(
        self,
        *,
        cwd: typing.Optional[str] = None,
        binary: typing.Optional[str] = None,
        env: typing.Optional[dict] = None,
        timeout: typing.Optional[float] = None,
        sessions: typing.Optional[typing.Literal["call", "kept"]] = None,
    ) -> None:
        self._process = Process(cwd=cwd, binary=binary, env=env, timeout=timeout)
        self._tool = Tool(name="code-belt", identity=_IDENTITY, exit_codes=_EXIT_CODES, types=globals())
        self._options = {"sessions": sessions}

    def _words(self, words: list, declared: list) -> list:
        set_ = [(name, self._options[name]) for name in declared if self._options[name] is not None]
        return words + [part for name, value in set_ for part in (f"--{name}", value)]

    def refs(
        self,
        *,
        target: "Selector",
        depth: typing.Optional["PositiveU32"] = None,
        expect: typing.Optional["ListExpectation"] = None,
        usage: typing.Optional["Usage"] = None,
    ) -> RefsValue:
        """What refers to a symbol."""
        request = Refs(target=target, depth=depth, expect=expect, usage=usage)
        words = self._words(["refs"], ["sessions"])
        return call(self._tool, self._process, words, request, "RefsValue")

    def unused(
        self,
        *,
        expect: typing.Optional["ListExpectation"] = None,
        scope: typing.Optional["WorkspacePath"] = None,
    ) -> UnusedAnswer:
        """Which declarations in a scope does nothing in the workspace refer to?"""
        request = Unused(expect=expect, scope=scope)
        words = self._words(["unused"], ["sessions"])
        return call(self._tool, self._process, words, request, "UnusedAnswer")

    def change_rename(
        self,
        *,
        new_name: str,
        target: "Selector",
        accept_gaps: typing.Optional[bool] = None,
        apply: typing.Optional[bool] = None,
    ) -> Effected:
        """Rename a symbol everywhere the compiler resolves it: plan the edits, or apply and verify them."""
        request = ChangeRename(new_name=new_name, target=target, accept_gaps=accept_gaps, apply=apply)
        words = self._words(["change","rename"], ["sessions"])
        return call(self._tool, self._process, words, request, "Effected")

    def change_delete(
        self,
        *,
        target: "Selector",
        accept_gaps: typing.Optional[bool] = None,
        apply: typing.Optional[bool] = None,
    ) -> Effected:
        """Delete a symbol or file only when live can-delete evidence is complete and empty."""
        request = ChangeDelete(target=target, accept_gaps=accept_gaps, apply=apply)
        words = self._words(["change","delete"], [])
        return call(self._tool, self._process, words, request, "Effected")

    def uses(
        self,
        *,
        target: "Selector",
        depth: typing.Optional["PositiveU32"] = None,
        expect: typing.Optional["ListExpectation"] = None,
        usage: typing.Optional["Usage"] = None,
    ) -> UsesValue:
        """What a symbol calls, reads and imports."""
        request = Uses(target=target, depth=depth, expect=expect, usage=usage)
        words = self._words(["uses"], ["sessions"])
        return call(self._tool, self._process, words, request, "UsesValue")
