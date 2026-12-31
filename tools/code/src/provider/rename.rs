//! The edits that a rename asks the language server for, placed in the text that Code Belt read.

use std::collections::BTreeMap;

use code_contract::{ChangeRefusal, EditRange, Gap, SymbolKind, WorkspacePath};
use lsp_types::request::{Rename, WillRenameFiles};
use lsp_types::{
    DocumentChangeOperation, DocumentChanges, FileRename, OneOf, Position, Range, RenameFilesParams, RenameParams, ResourceOp,
    TextDocumentEdit, TextEdit, Uri, WorkDoneProgressParams, WorkspaceEdit,
};

use crate::change;
use crate::session::{FailureKind, NoAnswer};
use crate::workspace::{Candidate, Occurrence};

use super::Provider;
use super::anew::names_alone;
use super::failure::{Failure, failed, with_the_way_on};
use super::text::{Lines, edit_range_of};

pub(super) type Edits = BTreeMap<WorkspacePath, Vec<Replacement>>;

/// The text edits of a workspace edit, by the document each names.
type ByUri = Vec<(Uri, Vec<TextEdit>)>;

/// The edits of a rename, and each file it renames, from and to.
type EditsAndFiles = (Edits, Vec<(WorkspacePath, WorkspacePath)>);

/// The refusal of a symbol that the server finds and does not rename.
pub(crate) fn cannot_rename() -> Failure {
    failed("the provider cannot rename the symbol at its declaration")
}

/// What a rename asks for: the edits placed in the texts Code Belt read, each file the server renames
/// with them (a Java public class names its file), and the gaps of the candidates.
pub(crate) struct Renamed {
    pub edits: Edits,
    pub files: Vec<(WorkspacePath, WorkspacePath)>,
    pub gaps: Vec<Gap>,
}

/// One edit of a rename, placed in the text that Code Belt read.
pub(crate) struct Replacement {
    pub span: EditRange,
    pub new_text: String,
}

impl Provider {
    /// The edits that the server gives for renaming the symbol declared at `at`, placed in the
    /// texts that Code Belt read, by file. `not_offered` gives the edits of a symbol that the
    /// server finds and does not rename.
    pub(crate) fn rename(
        &mut self,
        file: &WorkspacePath,
        at: &Occurrence,
        new_name: &str,
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        (not_offered, stop): (&dyn Fn() -> Result<Edits, Failure>, &dyn Fn() -> bool),
    ) -> Result<Renamed, Failure> {
        let mut gaps = self.prepare_rename(file, candidates, stop)?;
        let (mut edits, files) = self
            .asked_to_rename(file, at, new_name, candidates, stop)?
            .map_or_else(|| Ok((not_offered()?, Vec::new())), Ok::<_, Failure>)?;
        self.rename_through_exports(&mut edits, new_name, candidates, stop)?;
        for (implemented, renames) in self.left_with_the_old_name((file, at), new_name, (&edits, candidates), stop)? {
            edits.entry(implemented).or_default().extend(renames);
        }
        if self.serves(super::Language::Python) {
            let method = is_method(candidates, file, at);
            if !method {
                rename_in_type_strings(candidates, &mut edits, new_name)?;
                rename_in_exports(candidates, &mut edits, new_name)?;
            }
            gaps.extend(python_literal_gaps(candidates, &edits, method)?);
            gaps.extend(built_name_gaps(candidates, &edits, (file, at)));
        }
        Ok(Renamed { edits, files, gaps })
    }

    /// gopls infers a build for each open module. Remaining Go occurrences are opened
    /// when their bindings are requested. tsrs queues work for every open document, so
    /// interleave its normal import checks before that queue consumes the request deadline.
    fn prepare_rename(
        &mut self,
        target: &WorkspacePath,
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Gap>, Failure> {
        let go = self.serves(super::Language::Go);
        let width = if self.serves(super::Language::TypeScript) {
            256
        } else {
            usize::MAX
        };
        let documents: Vec<_> = candidates
            .iter()
            .filter(|(file, read)| !go || *file == target || !read.imports.is_empty())
            .collect();
        let mut gaps = Vec::new();
        for batch in documents.chunks(width) {
            batch
                .iter()
                .try_for_each(|(file, read)| self.open(file, &read.text, stop))?;
            for &(file, read) in batch {
                gaps.extend(self.unresolved_imports(file, read, stop)?.gaps(file));
            }
        }
        Ok(gaps)
    }

    /// The edits that the server gives for one place, and each file it renames, from and to.
    pub(super) fn renamed_at(
        &mut self,
        file: &WorkspacePath,
        at: &Occurrence,
        new_name: &str,
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        stop: &dyn Fn() -> bool,
    ) -> Result<EditsAndFiles, Failure> {
        self.asked_to_rename(file, at, new_name, candidates, stop)?
            .ok_or_else(cannot_rename)
    }

    /// The same, and nothing when the server gives no edit, or one that changes nothing: its word that
    /// it cannot rename the symbol there, as TypeScript 7 answers for a member that a JavaScript
    /// prototype assignment declares, and jdtls in a project that did not load.
    fn asked_to_rename(
        &mut self,
        file: &WorkspacePath,
        at: &Occurrence,
        new_name: &str,
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<EditsAndFiles>, Failure> {
        let params = RenameParams {
            text_document_position: self.place(file, at)?,
            new_name: new_name.to_owned(),
            work_done_progress_params: WorkDoneProgressParams::default(),
        };
        let Some(edit) = self
            .session
            .request::<Rename>(params, stop)
            .map_err(of_a_rename)?
        else {
            return Ok(None);
        };
        let (by_uri, moved) = edits_and_renames(edit)?;
        let files = moved
            .iter()
            .map(|(from, to)| Ok((self.file_of(from)?, self.file_of(to)?)))
            .collect::<Result<Vec<_>, Failure>>()?;
        let old = super::rename_implementations::old_name(file, at, candidates)?;
        let edits = self.placed(by_uri, &files, candidates, (old, new_name))?;
        Ok((!edits.is_empty() || !files.is_empty()).then_some((edits, files)))
    }

    /// The edits of each document placed in the text Code Belt read of it. An edit that names a file by
    /// the path a rename gives it is placed in the file it renames.
    fn placed(
        &self,
        by_uri: Vec<(Uri, Vec<TextEdit>)>,
        files: &[(WorkspacePath, WorkspacePath)],
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        names: (&str, &str),
    ) -> Result<Edits, Failure> {
        let mut placed = Edits::new();
        for (uri, edits) in by_uri.into_iter().filter(|(_, edits)| !edits.is_empty()) {
            let given = self.file_of(&uri)?;
            let edited = files
                .iter()
                .find(|(_, to)| to == &given)
                .map_or(given, |(from, _)| from.clone());
            let candidate = candidates.get(&edited).ok_or_else(|| {
                failed(format!(
                    "the rename edits {edited}, which holds no occurrence of the name"
                ))
            })?;
            let lines = Lines::of(&candidate.text);
            for edit in placed_in(&edited, &candidate.text, edits)? {
                let renames = names_alone(&edited, (&candidate.text, &lines), edit, names)?;
                placed.entry(edited.clone()).or_default().extend(renames);
            }
        }
        Ok(placed)
    }
}

/// A server that declines a rename has answered it, so the change is refused with its reason. Any
/// other failure is the server's own.
fn of_a_rename(none: NoAnswer) -> Failure {
    match none {
        NoAnswer::Failed(FailureKind::Declined, reason) => {
            let reason = with_the_way_on(reason);
            change::refused(ChangeRefusal::RenameDeclined { reason }).into()
        }
        other => other.into(),
    }
}

/// Whether the declaration at `at` is a method.
fn is_method(candidates: &BTreeMap<WorkspacePath, Candidate>, file: &WorkspacePath, at: &Occurrence) -> bool {
    candidates
        .get(file)
        .and_then(|read| crate::syntax::outline::outline(&read.text, file))
        .is_some_and(|outline| {
            outline
                .walk()
                .iter()
                .any(|(_, item)| item.start == at.start_byte && item.kind == SymbolKind::Method)
        })
}

/// basedpyright renames no name in the string that types a `cast` or bounds a `TypeVar`, though it
/// checks that name. In a file where it renamed the symbol itself, the same name in such a string is
/// the symbol; a name after a dot belongs to something else, and stays for the gaps.
fn rename_in_type_strings(
    candidates: &BTreeMap<WorkspacePath, Candidate>,
    edits: &mut Edits,
    new_name: &str,
) -> Result<(), Failure> {
    for (file, renamed) in edits {
        let Some(candidate) = candidates.get(file) else {
            continue;
        };
        let types = crate::syntax::python::type_strings(&candidate.text).unwrap_or_default();
        let missed = candidate
            .occurrences
            .iter()
            .filter(|occurrence| {
                types
                    .iter()
                    .any(|range| range.start < occurrence.start_byte && occurrence.end_byte < range.end)
            })
            .filter(|occurrence| !candidate.text[..occurrence.start_byte].ends_with('.'))
            .filter(|occurrence| {
                !renamed
                    .iter()
                    .any(|edit| edit.span.start() == occurrence.position)
            })
            .map(|occurrence| super::omitted::renamed(file, occurrence, new_name))
            .collect::<Result<Vec<_>, _>>()?;
        renamed.extend(missed);
    }
    Ok(())
}

/// basedpyright renames an entry of `__all__` in some answers and leaves it in others. Where the
/// rename changes the name that a module binds, the entry of that name is the same export.
fn rename_in_exports(
    candidates: &BTreeMap<WorkspacePath, Candidate>,
    edits: &mut Edits,
    new_name: &str,
) -> Result<(), Failure> {
    for (file, renamed) in edits {
        let missed = candidates
            .get(file)
            .map_or_else(Vec::new, |read| exports_left(read, renamed));
        for occurrence in missed {
            renamed.push(super::omitted::renamed(file, occurrence, new_name)?);
        }
    }
    Ok(())
}

/// The entries of `__all__` that keep the old name of something that the module binds by the new one.
fn exports_left<'c>(candidate: &'c Candidate, edits: &[Replacement]) -> Vec<&'c Occurrence> {
    let is_edited = |occurrence: &&Occurrence| {
        edits
            .iter()
            .any(|edit| edit.span.start() == occurrence.position)
    };
    let Some(exports) = crate::syntax::python::exports(&candidate.text) else {
        return Vec::new();
    };
    let (edited, left): (Vec<_>, Vec<_>) = candidate.occurrences.iter().partition(is_edited);
    let is_bound = |occurrence: &&Occurrence| exports.bound.contains(&occurrence.start_byte);
    let is_listed = |occurrence: &&Occurrence| {
        exports
            .listed
            .contains(&(occurrence.start_byte..occurrence.end_byte))
    };
    if edited.iter().any(is_bound) {
        left.into_iter().filter(is_listed).collect()
    } else {
        Vec::new()
    }
}

/// The places where a file that the rename edits puts a name together for a lookup, as
/// `globals()[f"_{name}"]` does, and where that name may be the old one.
fn built_name_gaps(
    candidates: &BTreeMap<WorkspacePath, Candidate>,
    edits: &Edits,
    (file, at): (&WorkspacePath, &Occurrence),
) -> Vec<Gap> {
    let old = candidates
        .get(file)
        .and_then(|read| read.text.get(at.start_byte..at.end_byte))
        .unwrap_or_default();
    edits
        .keys()
        .filter_map(|file| {
            let read = candidates.get(file)?;
            let at: Vec<_> = crate::syntax::python::built_names(&read.text)?
                .into_iter()
                .filter(|built| built.may_be(old))
                .filter_map(|built| crate::workspace::occurrence_at(&read.text, built.at, built.at).ok())
                .map(|built| built.position)
                .collect();
            (!at.is_empty()).then(|| {
                crate::answer::no_verdict(
                    file.clone(),
                    at,
                    "the code puts a name together here, and it may be the old name".to_owned(),
                )
            })
        })
        .collect()
}

/// A Python string can name a symbol at runtime, as `mock.patch` does, but the language server
/// cannot tell whether a string is such a reference. Comments, docstrings and pytest case IDs are
/// not runtime lookups, and a sentence cannot call a method.
fn python_literal_gaps(
    candidates: &BTreeMap<WorkspacePath, Candidate>,
    edits: &Edits,
    method: bool,
) -> Result<Vec<Gap>, Failure> {
    candidates
        .iter()
        .map(|(file, candidate)| {
            let prose = crate::syntax::python::prose(&candidate.text).ok_or_else(|| {
                failed(format!(
                    "{file} could not be parsed to distinguish Python prose"
                ))
            })?;
            let labels = crate::syntax::python::pytest_param_ids(&candidate.text).ok_or_else(|| {
                failed(format!(
                    "{file} could not be parsed to distinguish pytest case IDs"
                ))
            })?;
            let edited = edits.get(file).map_or(&[][..], Vec::as_slice);
            let at = candidate
                .occurrences
                .iter()
                .filter(|occurrence| !occurrence.is_code)
                .filter(|occurrence| {
                    !prose
                        .iter()
                        .any(|range| range.start <= occurrence.start_byte && occurrence.end_byte <= range.end)
                })
                .filter(|occurrence| {
                    !labels
                        .iter()
                        .any(|range| range.start <= occurrence.start_byte && occurrence.end_byte <= range.end)
                })
                .filter(|occurrence| {
                    !edited
                        .iter()
                        .any(|edit| edit.span.start() == occurrence.position)
                })
                .filter(|occurrence| {
                    !(method
                        && crate::syntax::python::mentioned_in_a_sentence(
                            &candidate.text,
                            occurrence.start_byte..occurrence.end_byte,
                        ))
                })
                .map(|occurrence| occurrence.position)
                .collect::<Vec<_>>();
            Ok((!at.is_empty()).then(|| {
                crate::answer::no_verdict(
                    file.clone(),
                    at,
                    "a Python string may name this symbol at runtime, but the language server cannot resolve string references"
                        .to_owned(),
                )
            }))
        })
        .collect::<Result<Vec<_>, Failure>>()
        .map(|gaps| gaps.into_iter().flatten().collect())
}

impl Provider {
    /// The edits that the server makes to the files that name `from` by its path, when it is
    /// renamed to `to`, as rust-analyzer renames a module declaration and every path through it.
    /// Each edited file is read by `read`, and the edits are placed in that text. The `candidates`,
    /// the files that could name the module, are opened first: basedpyright edits only the files it
    /// has open. `None`: the server does not offer file renames, and is not asked.
    pub(crate) fn rename_file(
        &mut self,
        (from, to): (&WorkspacePath, &WorkspacePath),
        candidates: &BTreeMap<WorkspacePath, Candidate>,
        read: &dyn Fn(&WorkspacePath) -> Result<String, Failure>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<Edits>, Failure> {
        if !self.capabilities.offers_file_rename() {
            return Ok(None);
        }
        for (candidate, text) in candidates {
            self.open(candidate, &text.text, stop)?;
        }
        // A request about a file makes basedpyright analyse it, and its file rename edits only
        // analysed files.
        for (candidate, text) in candidates {
            if let Some(first) = text.occurrences.first() {
                self.definitions(candidate, first, stop)?;
            }
        }
        let rename = FileRename { old_uri: self.uri(from)?.as_str().to_owned(), new_uri: self.uri(to)?.as_str().to_owned() };
        let params = RenameFilesParams { files: vec![rename] };
        let edit = self
            .session
            .request::<WillRenameFiles>(params, stop)?
            .unwrap_or_default();
        let mut placed = Edits::new();
        for (uri, edits) in edits_by_uri(edit)?
            .into_iter()
            .filter(|(_, edits)| !edits.is_empty())
        {
            let edited = self.file_of(&uri)?;
            let replacements = placed_in(&edited, &read(&edited)?, edits)?;
            placed.entry(edited).or_default().extend(replacements);
        }
        Ok(Some(placed))
    }
}

/// The range of an edit with each character held to its line: LSP 3.17 reads a character past the
/// end of a line as the end of that line, as ruby-lsp gives the indentation of a statement for a
/// place on the empty line after it.
fn held_to_lines(lines: &Lines<'_>, range: Range) -> Range {
    let held = |at: Position| {
        let length = lines
            .line(at.line)
            .map(|(_, line)| line.encode_utf16().count());
        let length = length.and_then(|length| u32::try_from(length).ok());
        Position::new(
            at.line,
            length.map_or(at.character, |length| at.character.min(length)),
        )
    };
    Range::new(held(range.start), held(range.end))
}

/// The text edits of a workspace edit by document. An edit that creates, renames or deletes a
/// file is refused.
pub(super) fn edits_by_uri(edit: WorkspaceEdit) -> Result<Vec<(Uri, Vec<TextEdit>)>, Failure> {
    let (by_uri, renames) = edits_and_renames(edit)?;
    if renames.is_empty() {
        Ok(by_uri)
    } else {
        Err(failed(
            "the provider change renames a file, which this change does not plan",
        ))
    }
}

/// The text edits of a workspace edit by document, and the files it renames, from and to. An edit
/// that creates or deletes a file is refused.
fn edits_and_renames(edit: WorkspaceEdit) -> Result<(ByUri, Vec<(Uri, Uri)>), Failure> {
    let mut by_uri: ByUri = edit.changes.unwrap_or_default().into_iter().collect();
    let mut renames = Vec::new();
    for operation in operations(edit.document_changes) {
        match operation {
            DocumentChangeOperation::Edit(edit) => by_uri.push(document_edits(edit)),
            DocumentChangeOperation::Op(ResourceOp::Rename(rename)) => renames.push((rename.old_uri, rename.new_uri)),
            DocumentChangeOperation::Op(ResourceOp::Create(_) | ResourceOp::Delete(_)) => {
                return Err(failed(
                    "the provider change creates or deletes a file, which Code Belt does not plan yet",
                ));
            }
        }
    }
    Ok((by_uri, renames))
}

/// The document changes of a workspace edit as one list of operations, whichever shape it has.
fn operations(changes: Option<DocumentChanges>) -> Vec<DocumentChangeOperation> {
    match changes {
        None => Vec::new(),
        Some(DocumentChanges::Edits(edits)) => edits
            .into_iter()
            .map(DocumentChangeOperation::Edit)
            .collect(),
        Some(DocumentChanges::Operations(operations)) => operations,
    }
}

/// The plain text edits of one document's edit, annotations dropped.
fn document_edits(edit: TextDocumentEdit) -> (Uri, Vec<TextEdit>) {
    let texts = edit.edits.into_iter().map(|one| match one {
        OneOf::Left(text) => text,
        OneOf::Right(annotated) => annotated.text_edit,
    });
    (edit.text_document.uri, texts.collect())
}

/// The edits of one file placed in the text that Code Belt read of it.
pub(super) fn placed_in(edited: &WorkspacePath, text: &str, edits: Vec<TextEdit>) -> Result<Vec<Replacement>, Failure> {
    let lines = Lines::of(text);
    edits
        .into_iter()
        .map(|edit| {
            let range = edit.range;
            replacement(edited, &lines, edit).ok_or_else(|| {
                failed(format!(
                    "the provider edit range {}:{}-{}:{} cannot be placed in {edited}",
                    range.start.line, range.start.character, range.end.line, range.end.character
                ))
            })
        })
        .collect()
}

/// One edit of the server, placed in a line of the text that Code Belt read.
fn replacement(file: &WorkspacePath, lines: &Lines<'_>, edit: TextEdit) -> Option<Replacement> {
    let range = edit.range;
    Some(Replacement { span: edit_range_of(file, lines, held_to_lines(lines, range))?, new_text: edit.new_text })
}

#[cfg(test)]
#[path = "rename_tests.rs"]
mod tests;
