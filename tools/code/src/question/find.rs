//! Declaration search across the syntax of every file.
use std::path::Path;

use ait_core::Outcome;
use code_contract::{Find, FindAnswer, FindOutcome, Gap, SymbolName, WorkspacePath};
use rayon::prelude::*;

use crate::provider::{LANGUAGES, Language};
use crate::session::service;
use crate::{Code, format_queries, shown, syntax, workspace};

use super::show::meaning::include_in_find;
use super::{Ending, settled_answer};

impl Code {
    /// What `find` answers for its request: the declarations of a name, or what the identifier at a
    /// place refers to.
    pub fn find(&self, request: &Find, stop: impl Fn() -> bool) -> FindOutcome {
        let question = || service::Question::Find(request.clone());
        if let Some(outcome) = self.kept(question, &stop) {
            return settled_answer(Ok(outcome));
        }
        settled_answer(match request {
            Find::Name { name, .. } => self.find_answer(name, &stop),
            Find::Place { file, at, .. } => self.find_at_place(file, *at, &stop),
        })
    }

    /// Where a name is declared, across the source files admitted before matching the name.
    fn find_answer(&self, name: &SymbolName, stop: &dyn Fn() -> bool) -> Result<FindOutcome, Ending> {
        let root = self.workspace();
        let wanted = name
            .parts()
            .last()
            .and_then(|part| syntax::formats::names::decode(part));
        let mut formats = workspace::Formats::default();
        let (sources, skipped) = workspace::source_texts(
            root,
            None,
            Language::of,
            wanted.as_ref().map(|_| &mut formats),
        )?;
        let (mut found, mut gaps, direct) = find_syntax(root, skipped, name, stop)?;
        let mut population = direct.saturating_add(u32::try_from(sources.len()).unwrap_or(u32::MAX));
        for language in LANGUAGES {
            let (declared, limits) = find_language(name, language, &sources, stop)?;
            found.extend(declared);
            gaps.extend(limits);
        }
        if let Some(wanted) = wanted {
            let (declared, limits, examined) = format_queries::find(root, name, &wanted, formats, stop)?;
            found.extend(declared);
            gaps.extend(limits);
            population = population.saturating_add(examined);
        }
        // A negative search still needs the full inventory, including files without a reader.
        if let Some(last) = name.parts().last().filter(|_| !found.is_empty()) {
            gaps.retain(|gap| !excludes_declaration(root, gap, last));
        }
        found.sort_by(|left, right| {
            let (left, right) = (&left.declaration.span, &right.declaration.span);
            (left.file(), left.start()).cmp(&(right.file(), right.start()))
        });
        let home = self.index_home.as_deref();
        gaps.extend(include_in_find(home, root, &mut found, stop)?);
        let answer = FindAnswer::Names { found };
        Ok(Outcome::settle(answer, population, gaps))
    }
}

/// The declarations of the name in the files of one language, read from the syntax of each file.
fn find_language(
    name: &SymbolName,
    language: Language,
    sources: &workspace::Sources,
    stop: &dyn Fn() -> bool,
) -> Result<(Vec<code_contract::Found>, Vec<Gap>), Ending> {
    let read: Vec<_> = candidates_for(sources, language, name)
        .into_par_iter()
        .map(|(file, text)| found_in(file, text, name.parts()))
        .collect();
    Ending::check_stop(stop)?;
    let (mut found, mut gaps) = (Vec::new(), Vec::new());
    for (declared, limits) in read {
        found.extend(declared);
        gaps.extend(limits);
    }
    found.retain(|item| item.declaration.kind != code_contract::SymbolKind::Implementation);
    Ok((found, gaps))
}

/// A declaration in any language must spell its final name part, literally or through an
/// escape. This cannot exclude references through aliases.
fn excludes_declaration(root: &Path, gap: &Gap, name: &str) -> bool {
    let file = match gap {
        Gap::UnreadLanguage { file, .. } | Gap::UnknownSqlDialect { file, .. } => file,
        Gap::UnparsedFile { file, .. } if has_syntax_reader(file) => file,
        _ => return false,
    };
    workspace::text(root, file)
        .is_ok_and(|text| !syntax::spelling::may_spell(Path::new(file.as_str()), &text, std::iter::once(name)))
}

/// Reads declaration syntax from files that have no language provider. Other gaps stay named.
fn find_syntax(
    root: &Path,
    skipped: Vec<Gap>,
    name: &SymbolName,
    stop: &dyn Fn() -> bool,
) -> Result<(Vec<code_contract::Found>, Vec<Gap>, u32), Ending> {
    let (mut found, mut gaps, mut population) = (Vec::new(), Vec::new(), 0u32);
    for gap in skipped {
        Ending::check_stop(stop)?;
        let Some(file) = syntax_file_of(&gap) else {
            gaps.push(gap);
            continue;
        };
        match workspace::text(root, file) {
            Ok(text) => {
                population = population.saturating_add(1);
                let (declarations, limits) = found_in(file, &text, name.parts());
                found.extend(declarations);
                gaps.extend(limits);
            }
            Err(reason) => gaps.push(Gap::UnreadableFile { file: file.clone(), reason }),
        }
    }
    Ok((found, gaps, population))
}

fn syntax_file_of(gap: &Gap) -> Option<&WorkspacePath> {
    let Gap::UnreadLanguage { file, .. } = gap else {
        return None;
    };
    has_syntax_reader(file).then_some(file)
}

fn has_syntax_reader(file: &WorkspacePath) -> bool {
    syntax::language::of(Path::new(file.as_str()))
        .and_then(syntax::syntax_only_origin)
        .is_some()
}

/// Selects files that could spell a declaration of the name, including TypeScript and Java
/// escapes.
fn candidates_for<'a>(
    sources: &'a workspace::Sources,
    language: Language,
    name: &SymbolName,
) -> Vec<(&'a WorkspacePath, &'a str)> {
    let spelled = name.parts().last().map_or("", String::as_str);
    sources
        .iter()
        .filter(|(_, (of, _))| *of == language)
        .filter(|(file, (_, text))| {
            if matches!(language, Language::TypeScript | Language::Java) && text.contains("\\u") {
                syntax::name_in_file(text, file, spelled).is_none_or(|names| !names.declares.is_empty())
            } else {
                text.contains(spelled)
            }
        })
        .map(|(file, (_, text))| (file, text.as_str()))
        .collect()
}

/// The declarations of the name in the outline of one file.
pub(crate) fn found_in(file: &WorkspacePath, text: &str, wanted: &[String]) -> (Vec<code_contract::Found>, Vec<Gap>) {
    let Some(outline) = syntax::outline::kept(text, file) else {
        return (Vec::new(), vec![unparsed(file)]);
    };
    match shown::Text::new(file, text).found(&outline, wanted) {
        Ok(found) => (found, Vec::new()),
        Err(reason) => (
            Vec::new(),
            vec![crate::answer::no_verdict(file.clone(), Vec::new(), reason)],
        ),
    }
}

fn unparsed(file: &WorkspacePath) -> Gap {
    Gap::UnparsedFile { file: file.clone(), origin: syntax::origin_for(file) }
}
