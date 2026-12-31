//! The places that name a moved stylesheet. tsrs and the component servers give no edits for the
//! path of a file that is not a script, so each quoted relative path that resolves to the
//! stylesheet is written again, a JSON value that spells its workspace path is replaced, and every
//! other quoted spelling of its file name is a gap.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use code_contract::{Edit, Gap, WorkspacePath};

use crate::Ending;
use crate::shown::Text;
use crate::workspace::{entries, reported_path};

/// The places, as edits and gaps, with the text of each edited file as it was read.
#[derive(Default)]
pub(super) struct Places {
    pub(super) edits: Vec<Edit>,
    pub(super) gaps: Vec<Gap>,
    pub(super) read: BTreeMap<WorkspacePath, String>,
}

pub(super) fn places(root: &Path, from: &WorkspacePath, to: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<Places, Ending> {
    let mut places = Places::default();
    let files = entries(root).into_iter().flatten().filter_map(|entry| {
        let file = entry
            .path()
            .strip_prefix(root)
            .ok()
            .and_then(reported_path)?;
        Some((file, std::fs::read_to_string(entry.path()).ok()?))
    });
    for (file, text) in files {
        Ending::check_stop(stop)?;
        if file == *from {
            places.gaps.extend(own_paths(&file, &text, from, to));
            continue;
        }
        let (edits, gaps) = spellings(&file, &text, (from, to))?;
        places.gaps.extend(gaps);
        if !edits.is_empty() {
            places.edits.extend(edits);
            places.read.insert(file, text);
        }
    }
    places
        .edits
        .sort_by(|left, right| (left.span.file(), left.span.start()).cmp(&(right.span.file(), right.span.start())));
    Ok(places)
}

/// Each quoted spelling of the moved file's name in one file: the edit that writes it again, or the
/// gap of a spelling that Code Belt does not resolve.
fn spellings(
    file: &WorkspacePath,
    text: &str,
    (from, to): (&WorkspacePath, &WorkspacePath),
) -> Result<(Vec<Edit>, Vec<Gap>), Ending> {
    let name = from.as_str().rsplit('/').next().unwrap_or_default();
    let place = Text::new(file, text);
    let placed = |reason: String| not_placed(&reason);
    let (mut edits, mut gaps) = (Vec::new(), Vec::new());
    for literal in quoted(text, name) {
        let spelled = text.get(literal.clone()).unwrap_or_default();
        if let Some(new_text) = written(file, spelled, from, to) {
            let span = place
                .span(literal.start, literal.end)
                .map_err(placed)?
                .into();
            edits.push(Edit { span, new_text });
        } else if spelled.rsplit('/').next() == Some(name) {
            gaps.push(crate::answer::no_verdict(
                file.clone(),
                vec![place.position(literal.start).map_err(placed)?],
                format!("{spelled:?} may name the moved stylesheet through a path that Code Belt does not resolve"),
            ));
        }
    }
    Ok((edits, gaps))
}

/// The new spelling of a quoted path that names `from`: a relative path from the same folder, or a
/// JSON value that spells the workspace path.
fn written(file: &WorkspacePath, spelled: &str, from: &WorkspacePath, to: &WorkspacePath) -> Option<String> {
    let folder = Path::new(file.as_str())
        .parent()
        .unwrap_or_else(|| Path::new(""));
    if spelled.starts_with("./") || spelled.starts_with("../") {
        return (reported_path(&folder.join(spelled)).as_ref() == Some(from)).then(|| relative(folder, to));
    }
    let json = Path::new(file.as_str())
        .extension()
        .is_some_and(|extension| extension == "json");
    (json && spelled.trim_start_matches("./") == from.as_str()).then(|| to.as_str().to_owned())
}

/// The relative path from a folder to a file, starting `./` or `../`.
fn relative(folder: &Path, file: &WorkspacePath) -> String {
    let target: Vec<_> = Path::new(file.as_str()).components().collect();
    let common = folder
        .components()
        .zip(&target)
        .take_while(|(left, right)| left == *right)
        .count();
    let up = folder.components().count() - common;
    let rest: Vec<_> = target
        .iter()
        .skip(common)
        .filter_map(|part| part.as_os_str().to_str())
        .collect();
    let mut path = if up == 0 {
        "./".to_owned()
    } else {
        "../".repeat(up)
    };
    path.push_str(&rest.join("/"));
    path
}

/// The byte ranges inside one pair of quotes, on one line, that hold `name`.
fn quoted<'t>(text: &'t str, name: &'t str) -> impl Iterator<Item = Range<usize>> + 't {
    let is_end = |c: char| matches!(c, '"' | '\'' | '`' | '\n');
    text.match_indices(name).filter_map(move |(at, _)| {
        let open = text[..at].rfind(is_end)?;
        let close = at + name.len() + text[at + name.len()..].find(is_end)?;
        let quote = text[open..].chars().next()?;
        (quote != '\n' && text[close..].starts_with(quote)).then_some(open + 1..close)
    })
}

/// A moved stylesheet that leaves its folder may name other files by relative paths that Code Belt does
/// not write again.
fn own_paths(file: &WorkspacePath, text: &str, from: &WorkspacePath, to: &WorkspacePath) -> Option<Gap> {
    let folder = |path: &WorkspacePath| Path::new(path.as_str()).parent().map(Path::to_path_buf);
    let at = ["\"./", "\"../", "'./", "'../", "url(."]
        .iter()
        .filter_map(|spelling| text.find(spelling))
        .min()?;
    (folder(from) != folder(to)).then(|| {
        crate::answer::no_verdict(
            file.clone(),
            Text::new(file, text).position(at).into_iter().collect(),
            "the moved stylesheet names a relative path that the move does not write again".to_owned(),
        )
    })
}

fn not_placed(reason: &str) -> Ending {
    super::super::malformed(&format!("a stylesheet path is outside its file: {reason}")).into()
}

/// Whether a gap of the projected resolution may concern the moved stylesheet: an import of a
/// stylesheet spells its file name, so an unresolved import of another name is not about it.
pub(super) fn may_name(gap: &Gap, from: &WorkspacePath, to: &WorkspacePath) -> bool {
    let Gap::UnresolvedImport { specifier, .. } = gap else {
        return true;
    };
    let last = specifier.rsplit('/').next().unwrap_or_default();
    [from, to]
        .iter()
        .any(|path| path.as_str().rsplit('/').next() == Some(last))
}
