//! `change batch`: every edit resolved against the files as they are read here, before any write,
//! and one plan of them that the change owner writes and checks. One refusal names every edit that
//! cannot be made.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::ops::Range;
use std::path::Path;

use ait_core::{Effected, Outcome};
use code_contract::{
    BadEdit, BatchChange, BatchDone, BatchEdit, BatchFile, BatchPlan, ChangeBatch, ChangeBatchOutcome, ChangeDelete, ChangeGap,
    ChangeIntent, ChangePlan, ChangeRefusal, Edit, EditFault, EditRange, FileChange, FileMode, PlannedFile, Provider, Refusal,
    Selector, WorkspacePath,
};

use crate::change::{self, Piece, Side, edit_refused as refused};
use crate::provider::Language;
use crate::shown::Text;
use crate::{Code, syntax, workspace};

use super::{Ending, selection, settled, unchanged};

/// The permission bits of a file that a batch creates.
const CREATED_MODE: u32 = 0o644;

impl Code {
    /// Plans a batch of edits, or with `apply` commits the plan through the change owner, which
    /// writes it and verifies it.
    pub(crate) fn change_batch(&self, request: &ChangeBatch, stop: impl Fn() -> bool) -> ChangeBatchOutcome {
        settled(self.batch(request, &stop))
    }

    fn batch(&self, request: &ChangeBatch, stop: &dyn Fn() -> bool) -> Result<ChangeBatchOutcome, Ending> {
        let (plan, left) = self.batch_plan(request, stop)?;
        let mut left: Vec<ChangeGap> = left
            .into_iter()
            .map(|BadEdit { edit, fault }| ChangeGap::LeftOut { edit, fault })
            .collect();
        if !request.apply {
            let population = u32::try_from(plan.files.len()).unwrap_or(u32::MAX);
            return Ok(Outcome::settle(
                Effected::Planned { plan },
                population,
                left,
            ));
        }
        let settled = self.commit(&plan.change, stop)?;
        let done = BatchDone { files: plan.files, change: settled.done };
        left.extend(settled.gaps);
        Ok(Outcome::settle(
            Effected::Applied { done },
            settled.population,
            left,
        ))
    }

    /// The plan of the edits that can be made, and each edit that a partial batch leaves out.
    fn batch_plan(&self, request: &ChangeBatch, stop: &dyn Fn() -> bool) -> Result<(BatchPlan, Vec<BadEdit>), Ending> {
        let edits = &request.edits;
        if edits.is_empty() {
            return Err(change::malformed("the batch holds no edit").into());
        }
        // A create or a delete takes its whole file, so it is read first, and any other edit of
        // that file overlaps it, wherever it stands in the list.
        let (whole, parts): (Vec<_>, Vec<_>) = (1..)
            .filter_map(NonZeroU32::new)
            .zip(edits)
            .partition(|(_, edit)| matches!(edit, BatchEdit::Create { .. } | BatchEdit::Delete { .. }));
        let mut planning = Planning::of(self);
        for (number, edit) in whole.into_iter().chain(parts) {
            Ending::check_stop(stop)?;
            planning.resolve(number, edit, stop)?;
        }
        planning.plan(edits, request.partial)
    }
}

/// What an edit does at its declaration.
enum At<'e> {
    Replace(&'e str),
    Insert(&'e str, Side),
}

fn replaced(text: &str, edit: Edit) -> Result<(Range<usize>, String), Unmade> {
    Ok((bytes_of(text, &edit.span)?, edit.new_text))
}

fn inserted(text: &str, node: &Range<usize>, written: &str, side: Side) -> Result<(Range<usize>, String), Unmade> {
    let (at, new_text) = change::inserted(text, node, written, side)?;
    Ok((at..at, new_text))
}

/// The bytes of a span of `text`.
fn bytes_of(text: &str, span: &EditRange) -> Result<Range<usize>, Unmade> {
    let (start, end) = change::offset(text, span.start())
        .zip(change::offset(text, span.end()))
        .ok_or_else(|| refused("the declaration lies outside its file"))?;
    Ok(start..end)
}

/// What one edit of an existing file takes: the bytes it replaces and what goes there.
type Taken = Vec<(Range<usize>, String)>;

/// A batch being resolved: each file as it was read, what each edit takes of it, and each edit
/// that cannot be made.
struct Planning<'c> {
    code: &'c Code,
    texts: BTreeMap<WorkspacePath, String>,
    pieces: BTreeMap<WorkspacePath, Vec<Piece>>,
    created: BTreeMap<WorkspacePath, (NonZeroU32, String)>,
    deleted: BTreeMap<WorkspacePath, NonZeroU32>,
    faults: BTreeMap<NonZeroU32, EditFault>,
    /// The files with an edit that cannot be made, whose other edits are not judged together.
    faulty: BTreeSet<WorkspacePath>,
}

impl<'c> Planning<'c> {
    const fn of(code: &'c Code) -> Self {
        Self {
            code,
            texts: BTreeMap::new(),
            pieces: BTreeMap::new(),
            created: BTreeMap::new(),
            deleted: BTreeMap::new(),
            faults: BTreeMap::new(),
            faulty: BTreeSet::new(),
        }
    }

    /// Takes one edit into the batch, or records why it cannot be made.
    fn resolve(&mut self, number: NonZeroU32, edit: &BatchEdit, stop: &dyn Fn() -> bool) -> Result<(), Ending> {
        let file = file_of(edit);
        let outcome = match &file {
            Ok(file) => self.take(number, file, edit, stop),
            Err(fault) => Err(Unmade::Fault(fault.clone())),
        };
        match outcome {
            Ok(()) => Ok(()),
            Err(Unmade::Fault(fault)) => {
                self.fault(number, file.ok(), fault);
                Ok(())
            }
            Err(Unmade::Ended(ending)) => Err(ending),
        }
    }

    /// An edit of a file that another edit creates or deletes overlaps it.
    fn unclaimed(&self, file: &WorkspacePath) -> Result<(), Unmade> {
        let claimed = self
            .created
            .get(file)
            .map(|(claim, _)| *claim)
            .or_else(|| self.deleted.get(file).copied());
        claimed.map_or(Ok(()), |with| Err(EditFault::Overlaps { with }.into()))
    }

    fn fault(&mut self, number: NonZeroU32, file: Option<WorkspacePath>, fault: EditFault) {
        self.faulty.extend(file);
        self.faults.entry(number).or_insert(fault);
    }

    fn take(
        &mut self,
        number: NonZeroU32,
        file: &WorkspacePath,
        edit: &BatchEdit,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Unmade> {
        self.unclaimed(file)?;
        writable(file)?;
        let taken = match edit {
            BatchEdit::Create { .. } | BatchEdit::Delete { .. } => return self.whole(number, file, edit, stop),
            BatchEdit::Swap { old, new, count, .. } => {
                let expected = count.unwrap_or(NonZeroU32::MIN);
                change::swapped(self.text(file)?, file, old, new, expected)?
            }
            BatchEdit::Replace { target, text } => vec![self.declared(file, target, &At::Replace(text))?],
            BatchEdit::InsertBefore { target, text } => vec![self.declared(file, target, &At::Insert(text, Side::Before))?],
            BatchEdit::InsertAfter { target, text } => vec![self.declared(file, target, &At::Insert(text, Side::After))?],
        };
        self.keep(number, file, taken)
    }

    /// A create or a delete.
    fn whole(
        &mut self,
        number: NonZeroU32,
        file: &WorkspacePath,
        edit: &BatchEdit,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Unmade> {
        if let BatchEdit::Create { contents, .. } = edit {
            self.create(number, file, contents)
        } else {
            self.delete(number, file, stop)
        }
    }

    /// Keeps what an edit takes of its file, when it changes something.
    fn keep(&mut self, number: NonZeroU32, file: &WorkspacePath, taken: Taken) -> Result<(), Unmade> {
        let text = self.text(file)?;
        if taken
            .iter()
            .all(|(range, new_text)| text.get(range.clone()) == Some(new_text.as_str()))
        {
            return Err(refused("the new text is the old one, so it changes nothing").into());
        }
        let pieces = self.pieces.entry(file.clone()).or_default();
        pieces.extend(
            taken
                .into_iter()
                .map(|(range, new_text)| Piece { number, range, new_text }),
        );
        Ok(())
    }

    /// The text of an existing file, read once through the writer's own admission: a file that it
    /// could not write is refused here.
    fn text(&mut self, file: &WorkspacePath) -> Result<&str, Unmade> {
        let root = self.code.workspace();
        let entry = match self.texts.entry(file.clone()) {
            std::collections::btree_map::Entry::Occupied(found) => found.into_mut(),
            std::collections::btree_map::Entry::Vacant(place) => {
                if workspace::missing_file(root, file) == Ok(true) {
                    return Err(refused(&format!("there is no file {file}")).into());
                }
                let (text, _) = change::read_file_state(root, file)?;
                place.insert(text)
            }
        };
        Ok(entry)
    }

    fn create(&mut self, number: NonZeroU32, file: &WorkspacePath, contents: &str) -> Result<(), Unmade> {
        change::require_absent(self.code.workspace(), file)?;
        fits(file, contents)?;
        if !parses(file, "", contents) {
            return Err(EditFault::NotParsed { file: file.clone() }.into());
        }
        self.created
            .insert(file.clone(), (number, contents.to_owned()));
        Ok(())
    }

    /// A delete takes the live `can-delete` rule of `change delete`: nothing may depend on the file.
    fn delete(&mut self, number: NonZeroU32, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<(), Unmade> {
        self.text(file)?;
        let request = ChangeDelete { target: Selector::File { file: file.clone() }, apply: false, accept_gaps: false };
        self.code.require_file_unused(&request, file, stop)?;
        self.deleted.insert(file.clone(), number);
        Ok(())
    }

    /// What an edit at a declaration takes: a format reader places a declaration of its file, and
    /// the syntax of the language places any other.
    fn declared(&mut self, file: &WorkspacePath, target: &Selector, at: &At<'_>) -> Result<(Range<usize>, String), Unmade> {
        let root = self.code.workspace();
        let text = self.text(file)?;
        let (_, name, line) = target.symbol()?;
        let Some(format) = change::replaced_format(file) else {
            let (name, declaration) = selection::declaration_in(text, target)?;
            return match at {
                At::Replace(new) => replaced(
                    text,
                    change::replacing(text, file, &name, &declaration, new)?.edit,
                ),
                At::Insert(written, side) => inserted(
                    text,
                    &change::declaration_node(text, file, &name, &declaration)?,
                    written,
                    *side,
                ),
            };
        };
        let sql = workspace::sql_dialect(root, file, format);
        let named = change::FormatTarget { file, text, sql, name, line };
        match at {
            At::Replace(new) => replaced(text, change::format_replacing(format, &named, new)?.edit),
            At::Insert(written, side) => {
                let extent = change::format_deleting(format, &named)?;
                inserted(text, &bytes_of(text, &extent.span)?, written, *side)
            }
        }
    }

    /// The plan of the batch with each edit that cannot be made, or the refusal that names them all:
    /// a partial batch is refused only when none of its edits can be made.
    fn plan(mut self, edits: &[BatchEdit], partial: bool) -> Result<(BatchPlan, Vec<BadEdit>), Ending> {
        self.judge_overlaps();
        if partial {
            self.judge_what_is_left();
        } else {
            self.judge_parses();
        }
        let refused = !self.faults.is_empty() && (!partial || !self.takes_something());
        let left: Vec<BadEdit> = std::mem::take(&mut self.faults)
            .into_iter()
            .map(|(edit, fault)| BadEdit { edit, fault })
            .collect();
        if refused {
            return Err(change::refused(ChangeRefusal::BatchRefused { edits: left }).into());
        }
        let kept: Vec<BatchEdit> = (1..)
            .zip(edits)
            .filter(|(number, _)| !left.iter().any(|bad| bad.edit.get() == *number))
            .map(|(_, edit)| edit.clone())
            .collect();
        Ok((self.built(&kept)?, left))
    }

    fn judge_overlaps(&mut self) {
        for (file, pieces) in &mut self.pieces {
            for BadEdit { edit, fault } in change::overlapping(pieces) {
                self.faulty.insert(file.clone());
                self.faults.entry(edit).or_insert(fault);
            }
        }
    }

    /// Takes out every edit with a fault and judges the rest as the batch, until no edit of what
    /// is left has one. An overlap takes out both of its edits.
    fn judge_what_is_left(&mut self) {
        let others: Vec<(NonZeroU32, NonZeroU32)> = self
            .faults
            .iter()
            .filter_map(|(edit, fault)| match fault {
                EditFault::Overlaps { with } => Some((*with, *edit)),
                _ => None,
            })
            .collect();
        for (edit, with) in others {
            self.faults
                .entry(edit)
                .or_insert(EditFault::Overlaps { with });
        }
        loop {
            let known = self.faults.len();
            self.leave_out();
            self.judge_parses();
            if self.faults.len() == known {
                return;
            }
        }
    }

    fn leave_out(&mut self) {
        let faults = &self.faults;
        for pieces in self.pieces.values_mut() {
            pieces.retain(|piece| !faults.contains_key(&piece.number));
        }
        self.pieces.retain(|_, pieces| !pieces.is_empty());
        self.created
            .retain(|_, (number, _)| !faults.contains_key(number));
        self.deleted
            .retain(|_, number| !faults.contains_key(number));
        self.faulty.clear();
    }

    fn takes_something(&self) -> bool {
        !(self.pieces.is_empty() && self.created.is_empty() && self.deleted.is_empty())
    }

    /// Each edited file must still parse, unless another edit of it already cannot be made.
    fn judge_parses(&mut self) {
        for (file, pieces) in &self.pieces {
            let Some(before) = self.texts.get(file).filter(|_| !self.faulty.contains(file)) else {
                continue;
            };
            for (number, fault) in breaking(file, before, pieces) {
                self.faults.entry(number).or_insert(fault);
            }
        }
    }

    fn built(self, edits: &[BatchEdit]) -> Result<BatchPlan, Ending> {
        let root = self.code.workspace();
        let mut built = Built::of(root);
        for (file, pieces) in &self.pieces {
            built.edited(file, self.texts.get(file), pieces)?;
        }
        for file in self.deleted.keys() {
            built.deleted(file, self.texts.get(file));
        }
        for (file, (_, contents)) in self.created {
            built.created(file, contents)?;
        }
        // A file that was read for an edit that is left out is no part of the plan.
        let digests: BTreeMap<_, _> = self
            .texts
            .iter()
            .filter(|(file, _)| self.pieces.contains_key(*file) || self.deleted.contains_key(*file))
            .map(|(file, text)| (file.clone(), blake3::hash(text.as_bytes())))
            .collect();
        let planned = digests
            .iter()
            .map(|(file, digest)| PlannedFile { file: file.clone(), digest: digest.to_hex().to_string() })
            .collect();
        let Built { mut files, written, changes, .. } = built;
        files.sort_by(|one, next| one.file.cmp(&next.file));
        let change = ChangePlan {
            rewrite_counts: Vec::new(),
            not_followed: Vec::new(),
            mentions: None,
            edits: written,
            file_changes: changes,
            files: planned,
            snapshot: unchanged(root, &digests)?,
            provider: Provider { name: "code-belt".to_owned(), version: env!("CARGO_PKG_VERSION").to_owned() },
            intent: Some(ChangeIntent::Batch { edits: edits.to_vec() }),
        };
        Ok(BatchPlan { files, change })
    }
}

/// The files of a plan as they are gathered: what the answer says of each, the edits of existing
/// files, and the files that appear or go.
struct Built<'r> {
    root: &'r Path,
    files: Vec<BatchFile>,
    written: Vec<Edit>,
    changes: Vec<FileChange>,
}

impl<'r> Built<'r> {
    const fn of(root: &'r Path) -> Self {
        Self { root, files: Vec::new(), written: Vec::new(), changes: Vec::new() }
    }

    fn file(&mut self, file: &WorkspacePath, change: BatchChange, added: u32, removed: u32) {
        let compiled = change::compiled_language(self.root, file).is_some();
        self.files
            .push(BatchFile { file: file.clone(), change, added, removed, compiled });
    }

    fn edited(&mut self, file: &WorkspacePath, text: Option<&String>, pieces: &[Piece]) -> Result<(), Ending> {
        let Some(text) = text else {
            return Ok(());
        };
        self.written.extend(edits_of(file, text, pieces)?);
        let (added, removed) = change::line_counts(text, pieces);
        self.file(file, BatchChange::Edited, added, removed);
        Ok(())
    }

    fn deleted(&mut self, file: &WorkspacePath, text: Option<&String>) {
        let removed = text.map_or(0, |text| lines(text));
        self.changes.push(FileChange::Delete { file: file.clone() });
        self.file(file, BatchChange::Deleted, 0, removed);
    }

    fn created(&mut self, file: WorkspacePath, contents: String) -> Result<(), Ending> {
        let mode = FileMode::new(CREATED_MODE).ok_or_else(|| change::malformed("the mode of a new file"))?;
        self.file(&file, BatchChange::Created, lines(&contents), 0);
        self.changes
            .push(FileChange::Create { file, contents, mode });
        Ok(())
    }
}

/// The edits of one file that leave it unable to stand: all of them when it would be too large,
/// else those that break its syntax alone, or all of them when only together they break it.
fn breaking(file: &WorkspacePath, before: &str, pieces: &[Piece]) -> Vec<(NonZeroU32, EditFault)> {
    let every = |fault: EditFault| {
        pieces
            .iter()
            .map(|piece| (piece.number, fault.clone()))
            .collect()
    };
    let after = change::applied(before, pieces);
    if let Err(fault) = fits(file, &after) {
        return every(fault);
    }
    if parses(file, before, &after) {
        return Vec::new();
    }
    let not_parsed = EditFault::NotParsed { file: file.clone() };
    let alone: Vec<_> = pieces
        .iter()
        .filter(|piece| {
            !parses(
                file,
                before,
                &change::applied(before, std::slice::from_ref(*piece)),
            )
        })
        .map(|piece| (piece.number, not_parsed.clone()))
        .collect();
    if alone.is_empty() {
        every(not_parsed)
    } else {
        alone
    }
}

/// Why one edit was not taken: a fault of the edit, or the ending of the whole batch.
enum Unmade {
    Fault(EditFault),
    Ended(Ending),
}

impl From<EditFault> for Unmade {
    fn from(fault: EditFault) -> Self {
        Self::Fault(fault)
    }
}

/// A refusal about one edit is its fault; a missing provider or a stop ends the batch.
impl From<Ending> for Unmade {
    fn from(ending: Ending) -> Self {
        match ending {
            Ending::Refused(refusal) => refusal.into(),
            ending => Self::Ended(ending),
        }
    }
}

impl From<Refusal> for Unmade {
    fn from(refusal: Refusal) -> Self {
        Self::Fault(match refusal {
            Refusal::TargetAmbiguous { declarations }
            | Refusal::ChangeRefused { why: ChangeRefusal::TargetSpansSeveral { declarations } } => {
                EditFault::Ambiguous { declarations }
            }
            refusal => refused(&refusal.to_string()),
        })
    }
}

/// The file that an edit is about.
fn file_of(edit: &BatchEdit) -> Result<WorkspacePath, EditFault> {
    match edit {
        BatchEdit::Swap { file, .. } | BatchEdit::Create { file, .. } | BatchEdit::Delete { file } => Ok(file.clone()),
        BatchEdit::Replace { target, .. } | BatchEdit::InsertBefore { target, .. } | BatchEdit::InsertAfter { target, .. } => {
            target
                .symbol()
                .map(|(file, ..)| file.clone())
                .map_err(|_| refused("it needs a declaration, written path#Name"))
        }
    }
}

/// Git's own folder and installed dependencies are outside what Code Belt changes.
fn writable(file: &WorkspacePath) -> Result<(), Unmade> {
    if workspace::is_in_package(file) || file.as_str().split('/').any(|part| part == ".git") {
        return Err(refused(&format!(
            "{file} is inside .git or node_modules, which no change writes"
        ))
        .into());
    }
    Ok(())
}

/// A file larger than the writer reads could not be checked or recovered.
fn fits(file: &WorkspacePath, text: &str) -> Result<(), EditFault> {
    if u64::try_from(text.len()).is_ok_and(|size| size <= change::MAX_BYTES) {
        Ok(())
    } else {
        Err(refused(&format!(
            "{file} would be larger than the change reads"
        )))
    }
}

/// Whether the text of a file still parses after the edits, where Code Belt reads its grammar. A text
/// that did not parse before is not judged.
fn parses(file: &WorkspacePath, before: &str, after: &str) -> bool {
    if let Some(language) = change::grammar_language(file) {
        return crate::pattern::parses_cleanly(language, file, before, after);
    }
    Language::of(Path::new(file.as_str())).is_none()
        || !syntax::parses_cleanly(before, file)
        || syntax::parses_cleanly(after, file)
}

/// The edits of one file as the plan writes them.
fn edits_of(file: &WorkspacePath, text: &str, pieces: &[Piece]) -> Result<Vec<Edit>, Ending> {
    let source = Text::new(file, text);
    let not_read = |reason: String| Refusal::TargetFileNotRead { file: file.clone(), reason };
    pieces
        .iter()
        .map(|piece| {
            let start = source.position(piece.range.start).map_err(not_read)?;
            let end = source.position(piece.range.end).map_err(not_read)?;
            // An insert is an empty range, which an edit holds and a span does not.
            let span = EditRange::new(file.clone(), start, end).map_err(not_read)?;
            Ok(Edit { span, new_text: piece.new_text.clone() })
        })
        .collect()
}

fn lines(text: &str) -> u32 {
    u32::try_from(text.lines().count()).unwrap_or(u32::MAX)
}
