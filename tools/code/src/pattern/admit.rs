//! Admission of one pattern against the files of one scope. Every file of the language is read,
//! parsed and searched. Each match is kept, excluded by a required capture that resolves
//! elsewhere, or made a gap when a required capture cannot be resolved at all.

use std::cell::LazyCell;
use std::collections::BTreeMap;
use std::path::Path;

use code_contract::{EvidenceSource, Gap, LanguageName, MatchRefusal, Origin, Pattern, Provider, Refusal, WorkspacePath};
use rayon::prelude::*;

use super::admitted::AdmittedMatches;
use super::engine::{self, Parse};
use super::grammar::Grammar;
use super::imports::Imports;
use super::place::Places;
use super::semantic::Semantic;
use crate::{Code, workspace};
use verdict::{Verdict, admit_hit};

mod verdict;

/// How an admission ends without matches: the scope or the pattern is refused, or the caller
/// stopped it.
#[derive(Clone, Debug)]
pub(crate) enum MatchEnding {
    Refused(MatchRefusal),
    Cancelled,
}

impl MatchEnding {
    pub(super) fn workspace_not_read(reason: &str) -> Self {
        Self::Refused(MatchRefusal::WorkspaceNotRead { reason: reason.to_owned() })
    }
}

/// How many files are searched at once, between two looks at whether the caller stopped.
const FILES_AT_ONCE: usize = 256;

/// The program that matches, as answers name it. Its version is the exact pin in the workspace
/// manifest, so a change of the pin is a change here.
const PROGRAM: (&str, &str) = ("ast-grep-core", "0.51.4");

/// The origin of every fact that the structural matcher gives.
pub(crate) fn origin() -> Origin {
    Origin {
        source: EvidenceSource::StructuralMatcher,
        program: Provider { name: PROGRAM.0.to_owned(), version: PROGRAM.1.to_owned() },
    }
}

/// Reads the files of `scope` (the whole workspace when it is none) that a search of `language`
/// reads, with a gap for each member that could not be read.
pub(crate) fn read_texts(
    code: &Code,
    language: LanguageName,
    scope: Option<&WorkspacePath>,
) -> Result<(BTreeMap<WorkspacePath, String>, Vec<Gap>), MatchEnding> {
    workspace::texts_of(code.workspace(), scope, |path| {
        Grammar::for_path(language, path).is_some()
    })
    .map_err(refusal)
}

/// Searches the files of `scope` (the whole workspace when it is none) for the pattern. `stop`
/// is asked between files, so a cancelled question stops before the next file is read.
pub(crate) fn admit_matches(
    code: &Code,
    pattern: &Pattern,
    scope: Option<&WorkspacePath>,
    stop: &dyn Fn() -> bool,
) -> Result<AdmittedMatches, MatchEnding> {
    let (texts, gaps) = read_texts(code, pattern.language(), scope)?;
    admit_texts(code, pattern, &texts, gaps, stop)
}

/// Searches the given texts, which are the files as they are now or as a rewrite in memory holds
/// them, for the pattern. `gaps` are the members that could not be read.
pub(crate) fn admit_texts(
    code: &Code,
    pattern: &Pattern,
    texts: &BTreeMap<WorkspacePath, String>,
    gaps: Vec<Gap>,
    stop: &dyn Fn() -> bool,
) -> Result<AdmittedMatches, MatchEnding> {
    let semantic = Semantic::begin(code, pattern, stop)?;
    let mut compiled: BTreeMap<Grammar, Result<ast_grep_core::Pattern, MatchEnding>> = Grammar::all_for(pattern.language())
        .into_iter()
        .map(|grammar| (grammar, compile_for(pattern, grammar)))
        .collect();
    refuse_unless_one_grammar_reads(&mut compiled)?;
    let mut admitted = AdmittedMatches { unread: gaps.len(), gaps, ..AdmittedMatches::default() };
    semantic.admit_texts(texts)?;
    let texts: Vec<_> = texts.iter().collect();
    for texts in texts.chunks(FILES_AT_ONCE) {
        let searched = texts
            .par_iter()
            .map(|(file, text)| search(pattern, &compiled, file, text))
            .collect::<Result<Vec<_>, _>>()?;
        for ((file, text), searched) in texts.iter().zip(searched) {
            if stop() {
                return Err(MatchEnding::Cancelled);
            }
            settle(&mut admitted, pattern, file, text, &semantic, searched);
        }
    }
    admitted.resolution = semantic.finish()?;
    Ok(admitted)
}

/// A pattern that no grammar of its language reads is invalid, and is refused with the reason of
/// the first grammar: a search for it would find nothing, and that must not read as no
/// match.
fn refuse_unless_one_grammar_reads(
    compiled: &mut BTreeMap<Grammar, Result<ast_grep_core::Pattern, MatchEnding>>,
) -> Result<(), MatchEnding> {
    if compiled.values().any(Result::is_ok) {
        return Ok(());
    }
    match compiled.pop_first() {
        Some((_, Err(refusal))) => Err(refusal),
        _ => Err(MatchEnding::Refused(MatchRefusal::InvalidPattern {
            reason: "the pattern language has no tree-sitter grammar".to_owned(),
        })),
    }
}

/// Compiles the pattern for one grammar. The language's own grammar is compiled before any file is
/// read, even when no file uses it, so that an invalid pattern is refused and not reported as no match.
fn compile_for(pattern: &Pattern, grammar: Grammar) -> Result<ast_grep_core::Pattern, MatchEnding> {
    engine::compile(pattern.text(), pattern.selector(), grammar)
        .map_err(|reason| MatchEnding::Refused(MatchRefusal::InvalidPattern { reason }))
}

/// What the syntax of one file holds for a pattern, before any capture is resolved.
#[derive(Default)]
struct Searched {
    /// The digest of the file, unless it does not parse and may hold a match.
    digest: Option<blake3::Hash>,
    imports: Imports,
    hits: Vec<engine::Hit>,
    /// The gap of each unread statement that may hold a match.
    gaps: Vec<Gap>,
    /// The gap of each Rust macro body that may hold a match.
    unresolved: Vec<Gap>,
}

/// Searches one file. A file that a grammar cannot read the pattern for, or that lacks a word that
/// every match spells, holds no match and is not parsed.
fn search(
    pattern: &Pattern,
    compiled: &BTreeMap<Grammar, Result<ast_grep_core::Pattern, MatchEnding>>,
    file: &WorkspacePath,
    text: &str,
) -> Result<Searched, MatchEnding> {
    let grammar = Grammar::for_path(pattern.language(), Path::new(file.as_str()))
        .ok_or_else(|| MatchEnding::workspace_not_read("a selected file has no admitted grammar"))?;
    // A pattern that one grammar reads as an error, such as JSX in a `.ts` file, cannot match a
    // file that is read with that grammar: the file is examined and holds no match.
    let Some(Ok(compiled)) = compiled.get(&grammar) else {
        return Ok(Searched::default());
    };
    let digest = Some(blake3::hash(text.as_bytes()));
    let words = spelled_words(pattern);
    if !grammar.ignores_case() && !engine::may_hold_a_match(text, words.as_deref()) {
        return Ok(Searched { digest, ..Searched::default() });
    }
    Ok(match engine::parse(text, grammar) {
        Parse::Parsed { tree, unread } => {
            let (mut hits, unresolved) = hits_of(pattern, compiled, file, grammar, text, &tree);
            let found: Vec<_> = hits.iter().map(|hit| hit.bytes.clone()).collect();
            let gaps = engine::unread_gaps(file, text, &unread, &found, words.as_deref(), grammar);
            hits.retain(|hit| !engine::overlaps_any(&unread, &hit.bytes));
            Searched { digest, imports: imports_for(pattern, &tree, grammar), hits, gaps, unresolved }
        }
        Parse::Damaged => damaged(file, text, words.as_deref(), digest),
    })
}

/// A file that does not parse is a gap when it may hold a match.
fn damaged(file: &WorkspacePath, text: &str, words: Option<&[String]>, digest: Option<blake3::Hash>) -> Searched {
    if engine::may_hold_a_match(text, words) {
        Searched { gaps: vec![Gap::UnparsedFile { file: file.clone(), origin: origin() }], ..Searched::default() }
    } else {
        Searched { digest, ..Searched::default() }
    }
}

/// The imports of a file, when a required capture must resolve to a module.
fn imports_for(pattern: &Pattern, tree: &engine::Tree, grammar: Grammar) -> Imports {
    let declarations_only = pattern
        .requires()
        .iter()
        .all(|requirement| requirement.declaration);
    if declarations_only {
        Imports::default()
    } else {
        Imports::of(tree, grammar)
    }
}

/// Adds what one file holds, in the order of the files: its hits whose required captures resolve,
/// and its gaps.
fn settle(
    admitted: &mut AdmittedMatches,
    pattern: &Pattern,
    file: &WorkspacePath,
    text: &str,
    semantic: &Semantic<'_>,
    searched: Searched,
) {
    let Searched { digest, imports, hits, gaps, mut unresolved } = searched;
    admitted.examined.push(file.clone());
    admitted
        .files
        .extend(digest.map(|digest| (file.clone(), digest)));
    admitted.gaps.extend(gaps);
    // Most files hold no hit.
    let places = LazyCell::new(|| Places::of(file, text));
    hits.into_iter()
        .map(|hit| admit_hit(&places, &imports, Some(semantic), pattern.requires(), hit))
        .for_each(|verdict| match verdict {
            Verdict::Kept(found) => admitted.matches.push(found),
            Verdict::Excluded => {}
            Verdict::Unresolved(gap) => unresolved.push(gap),
        });
    admitted.gaps.extend(verdict::merged(unresolved));
}

/// The hits of one file, with the gap of each Rust macro body that may hold a match.
fn hits_of(
    pattern: &Pattern,
    compiled: &ast_grep_core::Pattern,
    file: &WorkspacePath,
    grammar: Grammar,
    text: &str,
    tree: &engine::Tree,
) -> (Vec<engine::Hit>, Vec<Gap>) {
    let captures = pattern.captures();
    let mut hits = engine::hits(tree, compiled, &captures);
    if grammar != Grammar::Rust {
        return (hits, Vec::new());
    }
    let bodies = engine::macro_hits(tree, text, pattern.text(), compiled, &captures);
    hits.extend(bodies.hits);
    hits.sort_by_key(|hit| hit.bytes.start);
    let unread = bodies
        .unread
        .into_iter()
        .map(|at| unread_body(file, text, at));
    (hits, unread.collect())
}

/// The words that every match of the pattern spells. With a selector the pattern's text is the
/// context of the match, and a match need not spell it.
fn spelled_words(pattern: &Pattern) -> Option<Vec<String>> {
    pattern
        .selector()
        .is_none()
        .then(|| engine::literal_words(pattern.text()))
}

fn unread_body(file: &WorkspacePath, text: &str, at: usize) -> Gap {
    crate::answer::no_verdict(
        file.clone(),
        vec![super::place::position(text, at)],
        "a macro body here holds a word of the pattern but does not read as Rust syntax, so a match in it cannot be ruled out"
            .to_owned(),
    )
}

fn refusal(refusal: Refusal) -> MatchEnding {
    MatchEnding::Refused(match refusal {
        Refusal::TargetFileNotRead { file, reason } => MatchRefusal::ScopeNotRead { scope: file, reason },
        Refusal::WorkspaceNotRead { reason } => MatchRefusal::WorkspaceNotRead { reason },
        other => MatchRefusal::WorkspaceNotRead { reason: format!("{other:?}") },
    })
}
