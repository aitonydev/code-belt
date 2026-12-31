//! The live, read-only plan of a TypeScript file move.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{ChangeGap, Edit, FileChange, Gap, PlannedFile, Refusal, WorkspacePath};

use super::owner::{root_refusal, target_refusal};
use super::target::{Root, Target};
use crate::Ending;
use crate::graph::Naming;
use crate::provider::Language;
use crate::workspace::{self, Sources};

/// Each moved file, from its old path to its new one.
pub(crate) type Moves = BTreeMap<WorkspacePath, WorkspacePath>;

mod resolution;
mod stylesheet;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct MovePlan {
    from: WorkspacePath,
    to: WorkspacePath,
    edits: Vec<Edit>,
    files: Vec<PlannedFile>,
    snapshot: String,
    gaps: Vec<ChangeGap>,
    not_followed: Vec<Gap>,
    population: u32,
}

impl MovePlan {
    pub(super) fn outcome(self) -> code_contract::ChangeMoveOutcome {
        let plan = code_contract::ChangePlan {
            rewrite_counts: Vec::new(),
            not_followed: self.not_followed,
            mentions: None,
            edits: self.edits,
            file_changes: vec![FileChange::Rename { from: self.from.clone(), to: self.to.clone() }],
            files: self.files,
            snapshot: self.snapshot,
            provider: crate::graph::typescript_origin().program,
            intent: Some(code_contract::ChangeIntent::Move { from: self.from, to: self.to, accept_gaps: false }),
        };
        ait_core::Outcome::settle(
            ait_core::Effected::Planned { plan },
            self.population,
            self.gaps,
        )
    }
}

/// The edits of a move, given the component files that no TypeScript source names and that the
/// scan left unread: tsrs's edits in the sources, and the component server's in the component files,
/// with those files that the component server read.
pub(super) type ServerEdits<'e> = &'e dyn Fn(&[WorkspacePath]) -> Result<(Vec<Edit>, BTreeSet<WorkspacePath>), Ending>;

/// The plan of moving a TypeScript file, with the edits that tsrs gives for it once the move is
/// admitted, and the component server's for the component files that import it. Code Belt resolves
/// every import of a source again over the projected tree, so an edit that the server missed or got
/// wrong leaves a gap; a component file is checked by its own checker after the edits.
pub(super) fn preview(
    root: &Path,
    (from, to): (&WorkspacePath, &WorkspacePath),
    server_edits: ServerEdits<'_>,
    stop: &dyn Fn() -> bool,
) -> Result<MovePlan, Ending> {
    Ending::check_stop(stop)?;
    admit_paths(from, to)?;
    let descriptor = Root::open(root).map_err(root_refusal)?;
    let require_absent = || {
        descriptor
            .require_absent(to)
            .map_err(|fault| target_refusal(to, fault))
    };
    require_absent()?;
    let before = capture(root, stop)?;
    let (mut sources, gaps) = workspace::sources(root, None)?;
    sources.retain(|_, (language, _)| *language == Language::TypeScript);
    if !sources.contains_key(from) && !is_stylesheet(from) {
        return Err(super::malformed("the move source is outside the current TypeScript source scan").into());
    }
    let mut graph = crate::graph::module_edges(root, &sources, gaps, stop)?;
    let live = std::mem::take(&mut graph.gaps);
    let before_move = SortedGaps::read(root, live, &sources, (from, to), stop);
    let mut gaps = before_move.open.clone();
    let (edits, read, texts) = move_edits(root, (from, to), server_edits, &mut gaps, stop)?;
    let moves = Moves::from([(from.clone(), to.clone())]);
    let edits = resolution::with_relative_edits(&sources, &graph.edges, &moves, edits);
    let files = planned_files(&descriptor, from, &edits, &sources, &texts)?;
    let population = u32::try_from(sources.len()).unwrap_or(u32::MAX);
    // The gaps of before the move can be accepted, so the moved tree is judged beside them.
    if gaps.len() == before_move.open.len() {
        let projected = resolution::verify(root, sources, &graph.edges, &edits, &moves, stop)?;
        let opened = projected.gaps.into_iter().filter(|gap| {
            before_move.opens(gap, &gaps, (from, to))
                && !unread_file(gap).is_some_and(|file| read.contains(file))
                && (!is_stylesheet(from) || stylesheet::may_name(gap, from, to))
        });
        let opened: Vec<_> = opened.collect();
        gaps.extend(opened);
        crate::question::combine(&mut graph.read, projected.read)?;
    }
    require_current(root, &graph.read, stop)?;
    workspace::view::require_same(&before, &capture(root, stop)?)?;
    require_absent()?;
    Ok(MovePlan {
        from: from.clone(),
        to: to.clone(),
        edits,
        files,
        snapshot: move_snapshot(&before, &graph.read),
        population,
        gaps: gaps
            .into_iter()
            .map(|gap| ChangeGap::Search { gap })
            .collect(),
        not_followed: before_move.not_followed,
    })
}

/// What a folder move leaves to the TypeScript import edits: the relative imports that the server
/// did not edit, and a gap for each import that would then resolve to another file, or no longer
/// resolve. An import that already failed before the move is not one of them.
pub(crate) fn folder_resolution(
    root: &Path,
    moves: &Moves,
    edits: &[Edit],
    stop: &dyn Fn() -> bool,
) -> Result<(Vec<Edit>, Vec<Gap>), Ending> {
    let (mut sources, gaps) = workspace::sources(root, None)?;
    sources.retain(|_, (language, _)| *language == Language::TypeScript);
    let graph = crate::graph::module_edges(root, &sources, gaps, stop)?;
    let all = resolution::with_relative_edits(&sources, &graph.edges, moves, edits.to_vec());
    let mut projected = resolution::verify(root, sources, &graph.edges, &all, moves, stop)?;
    projected.gaps.retain(|gap| {
        let from = |file: &WorkspacePath| {
            moves
                .iter()
                .find(|(_, to)| *to == file)
                .map_or_else(|| file.clone(), |(from, _)| from.clone())
        };
        !graph.gaps.iter().any(|known| {
            known == gap
                || matches!((known, gap), (Gap::UnresolvedImport { file: before, specifier: old, .. }, Gap::UnresolvedImport { file, specifier, .. })
                    if old == specifier && *before == from(file))
        }) && !matches!(gap, Gap::UnreadLanguage { .. })
    });
    Ok((all, projected.gaps))
}

/// The gaps of the module graph before a move, by what they say about it.
struct SortedGaps<'n> {
    naming: Naming<'n>,
    /// The gaps that may hide a link to the moved file.
    open: Vec<Gap>,
    unrelated: Vec<Gap>,
    /// The computed module names that the move does not follow.
    not_followed: Vec<Gap>,
}

impl<'n> SortedGaps<'n> {
    /// An unresolved import that could lead to the destination counts: the move may resolve it.
    fn read(
        root: &'n Path,
        mut gaps: Vec<Gap>,
        sources: &Sources,
        (from, to): (&'n WorkspacePath, &'n WorkspacePath),
        stop: &'n dyn Fn() -> bool,
    ) -> Self {
        let naming = Naming::new(root, from, stop);
        let destination = Naming::new(root, to, stop);
        let unrelated = gaps
            .extract_if(.., |gap| {
                !(naming.may_name(gap) || is_unresolved_import(gap) && destination.may_name(gap))
            })
            .collect();
        let text = |file: &WorkspacePath| sources.get(file).map(|(_, text)| text.as_str());
        let not_followed = gaps
            .extract_if(.., |gap| is_computed_elsewhere(gap, from, to, &text))
            .collect();
        Self { naming, open: gaps, unrelated, not_followed }
    }

    /// Whether a gap of the moved tree is open: it may lead to the moved file, it is not `named`
    /// already, and it is not one that was there before and that the move leaves as it was.
    fn opens(&self, gap: &Gap, named: &[Gap], (from, to): (&WorkspacePath, &WorkspacePath)) -> bool {
        let known = || {
            self.unrelated
                .iter()
                .chain(&self.not_followed)
                .chain(named)
                .any(|known| known == gap || is_same_import(known, gap, from, to))
        };
        (is_unresolved_import(gap) || self.naming.may_name(gap)) && !known()
    }
}

/// Whether a file computes a module name when it runs and spells neither the moved file nor its
/// folder, so nothing in it leads there. The moved file's own computed names stay sound while it
/// stays in its folder.
fn is_computed_elsewhere<'t>(
    gap: &Gap,
    from: &WorkspacePath,
    to: &WorkspacePath,
    text: &dyn Fn(&WorkspacePath) -> Option<&'t str>,
) -> bool {
    let Gap::UnresolvedImport { file, specifier, .. } = gap else {
        return false;
    };
    if specifier != crate::graph::COMPUTED {
        return false;
    }
    let moved = Path::new(from.as_str());
    let folder = moved.parent();
    if file == from {
        return folder == Path::new(to.as_str()).parent();
    }
    let names = [moved.file_stem(), folder.and_then(Path::file_name)];
    let names = names
        .into_iter()
        .flatten()
        .filter_map(std::ffi::OsStr::to_str);
    text(file).is_some_and(|text| !crate::syntax::spelling::may_spell(Path::new(file.as_str()), text, names))
}

/// Whether two gaps are the same import, before and after the move. One that named no file before and
/// names the moved file after is the same place, whose first gap already says to read it.
fn is_same_import(before: &Gap, after: &Gap, from: &WorkspacePath, to: &WorkspacePath) -> bool {
    let same = |file: &WorkspacePath, now: &WorkspacePath| file == now || file == from && now == to;
    match (before, after) {
        (Gap::UnresolvedImport { file, specifier, .. }, Gap::UnresolvedImport { file: now, specifier: named, .. }) => {
            specifier == named && same(file, now)
        }
        (Gap::UnresolvedImport { file, at, .. }, Gap::NoVerdict { file: now, at: places, .. }) => {
            at == places && same(file, now)
        }
        _ => false,
    }
}

const fn is_unresolved_import(gap: &Gap) -> bool {
    matches!(gap, Gap::UnresolvedImport { .. })
}

/// The edits of a move, the unread files that their provider read, and the texts of the edited files
/// outside the scan.
type MoveEdits = (
    Vec<Edit>,
    BTreeSet<WorkspacePath>,
    BTreeMap<WorkspacePath, String>,
);

/// The edits of a move: a stylesheet's are the scan of the paths that name it, whose gaps replace
/// the module graph's; a script's are the language servers'.
fn move_edits(
    root: &Path,
    (from, to): (&WorkspacePath, &WorkspacePath),
    server_edits: ServerEdits<'_>,
    gaps: &mut Vec<Gap>,
    stop: &dyn Fn() -> bool,
) -> Result<MoveEdits, Ending> {
    if is_stylesheet(from) {
        let places = stylesheet::places(root, from, to, stop)?;
        *gaps = places.gaps;
        return Ok((places.edits, BTreeSet::new(), places.read));
    }
    let unread: Vec<WorkspacePath> = gaps.iter().filter_map(unread_file).cloned().collect();
    let (edits, read) = server_edits(&unread)?;
    gaps.retain(|gap| !unread_file(gap).is_some_and(|file| read.contains(file)));
    Ok((edits, read, BTreeMap::new()))
}

/// The file that a gap names as unread.
const fn unread_file(gap: &Gap) -> Option<&WorkspacePath> {
    match gap {
        Gap::UnreadLanguage { file, .. } => Some(file),
        _ => None,
    }
}

fn require_current(root: &Path, inputs: &workspace::Digests, stop: &dyn Fn() -> bool) -> Result<(), Ending> {
    for (file, expected) in inputs {
        Ending::check_stop(stop)?;
        let current = workspace::text(root, file)
            .ok()
            .map(|text| blake3::hash(text.as_bytes()));
        if current.as_ref() != Some(expected) {
            return Err(Refusal::SnapshotChanged { file: file.clone() }.into());
        }
    }
    Ok(())
}

fn move_snapshot(inventory: &workspace::Digests, resolution: &workspace::Digests) -> String {
    let mut digest = blake3::Hasher::new();
    digest.update(workspace::snapshot_name(inventory).as_bytes());
    digest.update(workspace::snapshot_name(resolution).as_bytes());
    digest.finalize().to_hex().to_string()
}

fn capture(root: &Path, stop: &dyn Fn() -> bool) -> Result<workspace::Digests, Ending> {
    let captured = workspace::capture(root, stop);
    Ending::check_stop(stop)?;
    captured.ok_or_else(|| super::malformed("the workspace snapshot could not be captured within the edit bounds").into())
}

/// A TypeScript file moves to another path with its extension; a change creates a missing folder.
fn admit_paths(from: &WorkspacePath, to: &WorkspacePath) -> Result<(), Refusal> {
    let source = Path::new(from.as_str());
    let destination = Path::new(to.as_str());
    if from == to {
        return Err(super::malformed("a move requires a different path"));
    }
    if source.extension() != destination.extension()
        || !(Language::of(source) == Some(Language::TypeScript) || is_stylesheet(from))
    {
        return Err(super::malformed(
            "a move requires TypeScript, JavaScript or CSS files with the same extension",
        ));
    }
    Ok(())
}

/// Whether a file is a stylesheet, which code imports for its effect and other stylesheets import.
fn is_stylesheet(file: &WorkspacePath) -> bool {
    crate::syntax::formats::Format::of(Path::new(file.as_str())) == Some(crate::syntax::formats::Format::CSS)
}

fn planned_files(
    root: &Root,
    from: &WorkspacePath,
    edits: &[Edit],
    sources: &Sources,
    texts: &BTreeMap<WorkspacePath, String>,
) -> Result<Vec<PlannedFile>, Ending> {
    let mut files = BTreeMap::new();
    for file in std::iter::once(from).chain(edits.iter().map(|edit| edit.span.file())) {
        if files.contains_key(file) {
            continue;
        }
        let live = Target::open(root, file).map_err(|fault| target_refusal(file, fault))?;
        // A file that the scan did not read, a component file, a moved stylesheet or a generated
        // declaration that Git ignores (Nuxt's `.nuxt/imports.d.ts`), had its edits placed in the
        // text read for them: the digest taken here guards it until the write.
        let current = sources
            .get(file)
            .map(|(_, text)| text)
            .or_else(|| texts.get(file))
            .is_none_or(|text| text.as_str() == live.text());
        if !current {
            return Err(Refusal::SnapshotChanged { file: file.clone() }.into());
        }
        files.insert(
            file.clone(),
            blake3::hash(live.text().as_bytes()).to_hex().to_string(),
        );
    }
    Ok(files
        .into_iter()
        .map(|(file, digest)| PlannedFile { file, digest })
        .collect())
}

#[cfg(test)]
#[path = "file_move_tests.rs"]
mod tests;
