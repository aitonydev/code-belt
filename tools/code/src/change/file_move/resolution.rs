//! Resolves the proposed imports over a projected source tree.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::Path;

use code_contract::{Edit, Gap, ModuleEdge, Position, Span, WorkspacePath};

use super::super::splice::splice;
use super::Moves;
use crate::Ending;
use crate::graph::typescript_module_edges_for_hypothetical_files;
use crate::workspace::{Digests, Sources};

/// Includes direct relative import edits the language server left unchanged.
pub(super) fn with_relative_edits(sources: &Sources, live: &[ModuleEdge], moves: &Moves, mut edits: Vec<Edit>) -> Vec<Edit> {
    let existing: Vec<_> = edits.iter().map(|edit| edit.span.clone()).collect();
    let additions: Vec<Edit> = live
        .iter()
        .filter_map(|edge| relative_edit(sources, edge, moves))
        .filter(|edit| !existing.contains(&edit.span))
        .collect();
    edits.extend(additions);
    edits.sort_by(|left, right| (&left.span, &left.new_text).cmp(&(&right.span, &right.new_text)));
    edits
}

fn relative_edit(sources: &Sources, edge: &ModuleEdge, moves: &Moves) -> Option<Edit> {
    let (_, text) = sources.get(edge.from.file())?;
    let span = &edge.from;
    let start = span.start();
    let end = span.end();
    if start.line != end.line {
        return None;
    }
    let line = text
        .lines()
        .nth(usize::try_from(start.line.get()).ok()?.checked_sub(1)?)?;
    let literal: String = line
        .chars()
        .skip(usize::try_from(start.column.get()).ok()?.checked_sub(1)?)
        .take(usize::try_from(end.column.get().checked_sub(start.column.get())?).ok()?)
        .collect();
    let quote = literal.chars().next()?;
    if !matches!(quote, '\'' | '"') || !literal.ends_with(quote) {
        return None;
    }
    let request = literal.get(1..literal.len().checked_sub(1)?)?;
    let replacement = moved_specifier(request, edge, moves)?;
    let start_column = NonZeroU32::new(start.column.get().checked_add(1)?)?;
    let end_column = NonZeroU32::new(end.column.get().checked_sub(1)?)?;
    let edit_span = Span::new(
        edge.from.file().clone(),
        Position { line: start.line, column: start_column },
        Position { line: end.line, column: end_column },
    )
    .ok()?
    .into();
    Some(Edit { span: edit_span, new_text: replacement })
}

/// The new specifier of a relative request that the move changes: a request for the moved file,
/// or a request of the moved file when it changes folder. `None` when the old text still holds.
fn moved_specifier(request: &str, edge: &ModuleEdge, moves: &Moves) -> Option<String> {
    let relative = request.starts_with("./") || request.starts_with("../");
    let old = [edge.from.file(), &edge.to];
    let [importer, target] = old.map(|file| moved(moves, file));
    if !relative || [importer, target] == old {
        return None;
    }
    let written = relative_specifier(
        request,
        Path::new(importer.as_str()).parent()?,
        Path::new(target.as_str()),
    )?;
    (written != request).then_some(written)
}

/// The suffixes that a specifier may write; any other dot belongs to the file's name.
const SUFFIXES: [&str; 14] = [
    ".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".mts", ".cts", ".json", ".css", ".scss", ".vue", ".svelte", ".astro",
];

/// The specifier by which a file of `folder` names `target`, with the suffix the old one wrote. A
/// request that named a folder's `index` file keeps naming the folder.
fn relative_specifier(request: &str, folder: &Path, target: &Path) -> Option<String> {
    let suffix = SUFFIXES
        .into_iter()
        .find(|suffix| request.ends_with(suffix));
    let mut named = target.with_extension("");
    if suffix.is_none() && named.ends_with("index") && !request.ends_with("/index") {
        named.pop();
    }
    let shared = folder
        .components()
        .zip(named.components())
        .take_while(|(left, right)| left == right)
        .count();
    let up = folder.components().count().checked_sub(shared)?;
    let rest = named
        .components()
        .skip(shared)
        .map(|part| part.as_os_str().to_str())
        .collect::<Option<Vec<_>>>()?
        .join("/");
    let prefix = if up == 0 {
        "./".to_owned()
    } else {
        "../".repeat(up)
    };
    Some(format!("{prefix}{rest}{}", suffix.unwrap_or_default()))
}

/// The path of a file after the moves.
fn moved<'m>(moves: &'m Moves, file: &'m WorkspacePath) -> &'m WorkspacePath {
    moves.get(file).unwrap_or(file)
}

type Overlay = BTreeMap<WorkspacePath, Option<Vec<u8>>>;

pub(super) struct Projection {
    pub(super) gaps: Vec<Gap>,
    pub(super) read: Digests,
}

pub(super) fn verify(
    root: &Path,
    mut sources: Sources,
    live: &[ModuleEdge],
    edits: &[Edit],
    moves: &Moves,
    stop: &dyn Fn() -> bool,
) -> Result<Projection, Ending> {
    let mut overlay = edited(&mut sources, edits)?;
    for (from, to) in moves {
        overlay.insert(from.clone(), None);
        let bytes = if let Some(source) = sources.remove(from) {
            let bytes = source.1.as_bytes().to_vec();
            sources.insert(to.clone(), source);
            bytes
        } else {
            // A stylesheet is no source of the scan; its importers resolve to its bytes at the new path.
            std::fs::read(root.join(from.as_str())).map_err(|_| super::super::malformed("the projected move has no source"))?
        };
        overlay.insert(to.clone(), Some(bytes));
    }

    let mut proposed = typescript_module_edges_for_hypothetical_files(root, &sources, overlay, stop)?;
    for file in moves
        .values()
        .chain(edits.iter().map(|edit| edit.span.file()))
    {
        proposed.read.remove(file);
    }
    let mut gaps = proposed.gaps;
    gaps.extend(changed(live, &proposed.edges, moves));
    Ok(Projection { gaps, read: proposed.read })
}

/// The bytes of each source that the edits change, with the edits made in the sources too. A component
/// file is no source of the scan; its own checker reads its edits.
fn edited(sources: &mut Sources, edits: &[Edit]) -> Result<Overlay, Ending> {
    let mut overlay = Overlay::new();
    for edits in edits.chunk_by(|a, b| a.span.file() == b.span.file()) {
        let file = edits.first().map(|edit| edit.span.file());
        if let Some((file, (_, text))) = file.and_then(|file| Some((file, sources.get_mut(file)?))) {
            *text = splice(text, file, edits)?;
            overlay.insert(file.clone(), Some(text.as_bytes().to_vec()));
        }
    }
    Ok(overlay)
}

fn changed(live: &[ModuleEdge], proposed: &[ModuleEdge], moves: &Moves) -> Vec<Gap> {
    // Literal edits can shift later columns, but cannot add, remove or reorder request sites.
    let mut expected = BTreeMap::<_, Vec<_>>::new();
    for edge in live {
        expected
            .entry(moved(moves, edge.from.file()))
            .or_default()
            .push((moved(moves, &edge.to), edge.kind));
    }
    let mut gaps = Vec::new();
    for edges in proposed.chunk_by(|a, b| a.from.file() == b.from.file()) {
        let Some(first) = edges.first() else { continue };
        let file = first.from.file();
        let wanted = expected.remove(file).unwrap_or_default();
        let actual = edges.iter().map(|edge| (&edge.to, edge.kind));
        if let Some(index) = first_difference(wanted.iter().copied(), actual) {
            gaps.push(changed_import(file, edges.get(index)));
        }
    }
    gaps.extend(expected.into_keys().map(|file| changed_import(file, None)));
    gaps
}

fn first_difference<T: Eq>(before: impl ExactSizeIterator<Item = T>, after: impl ExactSizeIterator<Item = T>) -> Option<usize> {
    let common = before.len().min(after.len());
    let length_differs = before.len() != after.len();
    before
        .zip(after)
        .position(|(old, new)| old != new)
        .or_else(|| length_differs.then_some(common))
}

fn changed_import(file: &WorkspacePath, edge: Option<&ModuleEdge>) -> Gap {
    crate::answer::no_verdict(
        file.clone(),
        edge.map(|edge| edge.from.start()).into_iter().collect(),
        "an import would resolve differently after the move".to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::relative_specifier;

    #[test]
    fn a_specifier_is_written_from_its_folder_with_the_suffix_that_the_old_one_wrote() {
        let written = |request, folder, target| relative_specifier(request, Path::new(folder), Path::new(target));
        for (request, folder, target, expected) in [
            ("./a", "src", "src/deep/a.ts", "./deep/a"),
            ("./a.js", "src/x", "src/y/a.ts", "../y/a.js"),
            ("./a.test", "", "lib/a.test.ts", "./lib/a.test"),
            ("./View.vue", "src/deep", "src/View.vue", "../View.vue"),
            ("./parts", "src/deep", "src/parts/index.ts", "../parts"),
            ("./parts/index", "src", "lib/index.ts", "../lib/index"),
        ] {
            assert_eq!(
                written(request, folder, target).as_deref(),
                Some(expected),
                "{request}"
            );
        }
    }
}
