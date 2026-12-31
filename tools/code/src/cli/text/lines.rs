//! The lines that every answer prints: a line, a section, the evidence gaps, and an outcome that
//! holds no whole answer.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use ait_core::Outcome;
use code_contract::{Gap, Position, WorkspacePath};

pub(crate) fn line(text: &mut String, content: &str) {
    text.push_str(content);
    text.push('\n');
}

/// A heading and one line for each item; nothing at all when there is no item.
pub(crate) fn section(text: &mut String, heading: &str, lines: impl IntoIterator<Item = String>) {
    let mut lines = lines.into_iter().peekable();
    if lines.peek().is_some() {
        line(text, heading);
    }
    for content in lines {
        line(text, &content);
    }
}

/// Group destinations in first-seen order and retain every source location.
#[derive(Default)]
pub(super) struct Targets {
    listed: Vec<(String, Vec<String>)>,
    index: HashMap<String, usize>,
}

impl Targets {
    pub(super) fn add(&mut self, target: String, at: String) {
        let listed = &mut self.listed;
        let place = *self.index.entry(target.clone()).or_insert_with(|| {
            listed.push((target, Vec::new()));
            listed.len() - 1
        });
        if let Some((_, places)) = self.listed.get_mut(place) {
            places.push(at);
        }
    }

    pub(super) fn lines(&self) -> impl Iterator<Item = String> + '_ {
        self.listed
            .iter()
            .map(|(target, places)| format!("  {target} at {}", places.join(" · ")))
    }
}

/// The most files that one group of gaps names in the text. The JSON form names every one.
const GROUP_FILES: usize = 30;

/// The most places that one group of gaps gives in the text. A longer group counts them for each
/// file, since nobody follows hundreds of places one by one; the JSON form gives every one.
const GROUP_PLACES: usize = 40;

/// The places of one file that share a cause.
type Site<'a> = (&'a Gap, &'a WorkspacePath, &'a [Position]);

/// The gaps that share a cause, each said once with its places.
#[derive(Default)]
struct Grouped<'a> {
    verdicts: BTreeMap<&'a String, Vec<Site<'a>>>,
    unread: BTreeMap<&'a str, Vec<(&'a Gap, &'a WorkspacePath)>>,
    unresolved: Vec<(&'a Gap, &'a WorkspacePath, &'a str)>,
}

impl<'a> Grouped<'a> {
    /// Keeps a gap that shares its cause with others, or gives it back to be said as it is.
    fn keep(&mut self, gap: &'a Gap) -> Option<&'a Gap> {
        match gap {
            Gap::NoVerdict { file, at, reason, missing_target: None } => {
                self.verdicts
                    .entry(reason)
                    .or_default()
                    .push((gap, file, at.as_slice()));
            }
            Gap::UnreadLanguage { file, language } => self.unread.entry(language).or_default().push((gap, file)),
            Gap::UnresolvedImport { file, specifier, .. } => self.unresolved.push((gap, file, specifier)),
            _ => return Some(gap),
        }
        None
    }
}

/// List ordinary gaps first, then each shared cause once. A missing target is separate evidence
/// even with the same reason.
pub(crate) fn gap_lines(text: &mut String, gaps: &[Gap]) {
    if !gaps.is_empty() {
        line(text, "evidence gaps:");
    }
    let mut grouped = Grouped::default();
    for gap in gaps {
        if let Some(alone) = grouped.keep(gap) {
            let _ = writeln!(text, "  {alone}");
        }
    }
    for (reason, sites) in &grouped.verdicts {
        verdict_sites(text, reason, sites);
    }
    for (language, held) in &grouped.unread {
        unread_files(text, language, held);
    }
    unresolved_imports(text, &grouped.unresolved);
}

fn unread_files(text: &mut String, language: &str, held: &[(&Gap, &WorkspacePath)]) {
    if let [(gap, _)] = held {
        let _ = writeln!(text, "  {gap}");
        return;
    }
    let _ = writeln!(
        text,
        "  {} gaps: files in {language}, a language that no provider reads for this question, hold the name; each may hold a reference:",
        held.len()
    );
    files(text, held.iter().map(|(_, file)| *file));
}

fn unresolved_imports(text: &mut String, held: &[(&Gap, &WorkspacePath, &str)]) {
    if let [(gap, ..)] = held {
        let _ = writeln!(text, "  {gap}");
        return;
    }
    if held.is_empty() {
        return;
    }
    let specifiers: BTreeSet<&str> = held.iter().map(|(_, _, specifier)| *specifier).collect();
    let named: Vec<&str> = specifiers.iter().take(8).copied().collect();
    let _ = writeln!(
        text,
        "  {} gaps: imports that do not resolve: {}{}. Install the dependencies of the project, then ask again. In:",
        held.len(),
        named.join(", "),
        more(specifiers.len(), named.len(), "names")
    );
    files(text, held.iter().map(|(_, file, _)| *file));
}

/// Each file once, on one line, with the count of those that the line leaves to `--json`.
fn files<'a>(text: &mut String, files: impl Iterator<Item = &'a WorkspacePath>) {
    let all: BTreeSet<&WorkspacePath> = files.collect();
    let named: Vec<&str> = all
        .iter()
        .take(GROUP_FILES)
        .map(|file| file.as_str())
        .collect();
    let _ = writeln!(
        text,
        "    {}{}",
        named.join(" · "),
        more(all.len(), named.len(), "files")
    );
}

fn more(all: usize, shown: usize, noun: &str) -> String {
    if all == shown {
        String::new()
    } else {
        format!(" · +{} more {noun} (--json)", all - shown)
    }
}

fn verdict_sites(text: &mut String, reason: &str, sites: &[Site<'_>]) {
    if let [(gap, file, at)] = sites {
        let _ = match at {
            [] => writeln!(text, "  {file} — {reason}"),
            _ => writeln!(text, "  {gap}"),
        };
        return;
    }
    let _ = writeln!(
        text,
        "  {} without a verdict — {reason}",
        ait_cli::count_noun(sites.len(), "gap")
    );
    let mut files = BTreeMap::<_, Vec<_>>::new();
    for &(_, file, at) in sites {
        files.entry(file).or_default().push(at);
    }
    if sites.iter().map(|(.., at)| at.len()).sum::<usize>() > GROUP_PLACES {
        counted_places(text, &files);
        return;
    }
    for (file, locations) in files {
        let locations = locations
            .into_iter()
            .map(|at| match at {
                [] => "no position".to_owned(),
                at => at
                    .iter()
                    .map(Position::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            })
            .collect::<Vec<_>>();
        let _ = writeln!(text, "    {file}  {}", locations.join(" · "));
    }
}

/// How many places each file holds, on one line, with the most first.
fn counted_places(text: &mut String, files: &BTreeMap<&WorkspacePath, Vec<&[Position]>>) {
    let mut counted: Vec<(usize, &WorkspacePath)> = files
        .iter()
        .map(|(file, places)| (places.iter().map(|at| at.len()).sum(), *file))
        .collect();
    counted.sort_by_key(|(places, file)| (std::cmp::Reverse(*places), *file));
    let named: Vec<String> = counted
        .iter()
        .take(GROUP_FILES)
        .map(|(places, file)| format!("{file} ×{places}"))
        .collect();
    let _ = writeln!(
        text,
        "    places in each file, which --json gives: {}{}",
        named.join(" · "),
        more(counted.len(), named.len(), "files")
    );
}

/// The text of an outcome that holds no whole answer: a refusal, a missing tool or a stop. A
/// change is never incomplete, so it says so if it ever is.
pub(crate) fn without_answer<T, G>(outcome: &Outcome<T, G, code_contract::Refusal>) -> String {
    match outcome {
        Outcome::Refused { refusal } => format!("refused: {refusal}"),
        Outcome::Unavailable { missing } => missing.to_string(),
        Outcome::Incomplete { .. } => "incomplete: a change is never incomplete".to_owned(),
        Outcome::Answered { .. } | Outcome::Cancelled {} => "cancelled: the question was stopped before it ended".to_owned(),
    }
}
