//! The file and declaration queries that can run from format syntax alone.

use std::path::Path;

use ait_core::Outcome;
use code_contract::{Found, Gap, Refusal, ShowAnswer, ShowOutcome, ShownSymbol, SourcedDeclaration, SymbolName, WorkspacePath};
use rayon::prelude::*;

use crate::Ending;
use crate::question::Subject;
use crate::shown::Text;
use crate::syntax::{
    formats::{Document, Format, ParseFailure},
    outline::Outline,
};
use crate::workspace;

mod gaps;
mod search;

pub(super) use gaps::document_gaps;
pub(crate) use gaps::spells;

pub(super) fn show(
    format: Format,
    subject: Subject<'_>,
    source: &str,
    sql: Option<crate::syntax::formats::SqlDialect>,
) -> Result<ShowOutcome, Refusal> {
    let file = subject.file;
    let not_read = |reason| Refusal::TargetFileNotRead { file: file.clone(), reason };
    let text = Text::new(file, source);
    let parsed = format.kept(source, sql);
    let (outline, mut gaps) = match parsed {
        Ok(parsed) => (parsed.outline(source), document_gaps(&text, &parsed, None)),
        Err(failure) => (Outline::default(), vec![parse_gap(format, file, failure)]),
    };
    let answer = match subject.name {
        None => {
            let mut file_outline = text.file_outline(&outline).map_err(not_read)?;
            if Path::new(file.as_str())
                .file_name()
                .is_some_and(|name| name == "package.json")
            {
                match crate::conventions::package_entry_points(source.as_bytes()) {
                    Ok(entries) => file_outline.package_entry_points = entries,
                    Err(reason) => gaps.push(Gap::UnreadableFile { file: file.clone(), reason }),
                }
            }
            ShowAnswer::File {
                meaning: crate::question::pending_meaning(&file_outline),
                outline: file_outline,
                validation: Vec::new(),
                next: None,
            }
        }
        Some(name) => ShowAnswer::Symbol { symbol: show_symbol(format, &text, &outline, name, subject.line, &gaps)? },
    };
    Ok(Outcome::settle(answer, 1, gaps))
}

fn show_symbol(
    format: Format,
    text: &Text<'_>,
    outline: &Outline,
    name: &SymbolName,
    line: Option<std::num::NonZeroU32>,
    gaps: &[Gap],
) -> Result<ShownSymbol, Refusal> {
    let mut found = text
        .found(outline, name.parts())
        .map_err(|reason| Refusal::TargetFileNotRead { file: text.file.clone(), reason })?;
    found.retain(|item| line.is_none_or(|line| item.declaration.span.start().line == line));
    let declarations = match found.len() {
        0 if gaps.is_empty() => {
            return Err(Refusal::SymbolNotFound { file: text.file.clone(), name: name.clone() });
        }
        0 | 1 => found
            .into_iter()
            .map(|item| SourcedDeclaration { source: text.source(item.declaration.lines), declaration: item.declaration })
            .collect(),
        _ if declares_one_name(format, &found) => found
            .into_iter()
            .map(|item| SourcedDeclaration { source: text.source(item.declaration.lines), declaration: item.declaration })
            .collect(),
        _ => {
            return Err(Refusal::TargetAmbiguous {
                declarations: found
                    .into_iter()
                    .map(|item| item.declaration.span)
                    .collect(),
            });
        }
    };
    Ok(ShownSymbol { name: name.clone(), declarations })
}

/// Whether the declarations of a stylesheet are one name: the cascade lets a custom property or a
/// class be declared in any number of rules, so they differ only when their kinds do.
fn declares_one_name(format: Format, found: &[Found]) -> bool {
    format.language_name() == code_contract::LanguageName::Css
        && found
            .iter()
            .all(|item| Some(item.declaration.kind) == found.first().map(|first| first.declaration.kind))
}

/// The files that are examined between two looks at whether the caller stopped.
const TURN: usize = 512;

pub(super) fn find(
    root: &Path,
    name: &SymbolName,
    wanted: &str,
    (sources, mut gaps): workspace::Formats,
    stop: &dyn Fn() -> bool,
) -> Result<(Vec<Found>, Vec<Gap>, u32), Ending> {
    let mut population = u32::try_from(gaps.len()).unwrap_or(u32::MAX);
    let mut declarations = Vec::new();
    let sources: Vec<_> = sources.into_iter().collect();
    for turn in sources.chunks(TURN) {
        Ending::check_stop(stop)?;
        let examined = turn
            .par_iter()
            .map(|(file, format)| find_in(root, (file, *format), name.parts(), wanted))
            .collect::<Result<Vec<_>, _>>()?;
        for (found, limits) in examined {
            population = population.saturating_add(u32::from(!found.is_empty() || !limits.is_empty()));
            declarations.extend(found);
            gaps.extend(limits);
        }
    }
    Ok((declarations, gaps, population))
}

/// The declarations of the name in one file, and what keeps the file from settling the question. A
/// file that is known not to declare the name is not parsed.
fn find_in(
    root: &Path,
    (file, format): (&WorkspacePath, Format),
    parts: &[String],
    wanted: &str,
) -> Result<(Vec<Found>, Vec<Gap>), Refusal> {
    let source = match workspace::text(root, file) {
        Ok(source) => source,
        Err(reason) => {
            return Ok((
                Vec::new(),
                vec![Gap::UnreadableFile { file: file.clone(), reason }],
            ));
        }
    };
    let sql = workspace::sql_dialect(root, file, format);
    let Some(key) = search::candidate((format, sql), &source, wanted, parts) else {
        return Ok((Vec::new(), Vec::new()));
    };
    match format.kept(&source, sql) {
        Ok(document) => declared_in(&Text::new(file, &source), &document, key, parts, wanted),
        Err(failure) => {
            let gap = may_declare(format, &source, wanted).then(|| parse_gap(format, file, failure));
            Ok((Vec::new(), gap.into_iter().collect()))
        }
    }
}

fn declared_in(
    text: &Text<'_>,
    document: &Document,
    key: search::Key,
    parts: &[String],
    wanted: &str,
) -> Result<(Vec<Found>, Vec<Gap>), Refusal> {
    // A duplicate JSON key can also make any descendant path ambiguous.
    let gap_name = (key.0 != code_contract::LanguageName::Json).then_some(wanted);
    let gaps = document_gaps(text, document, gap_name);
    if !search::declares(&key, parts) {
        return Ok((Vec::new(), gaps));
    }
    let outline = document.outline(text.source);
    search::remember(key, document, &outline);
    let found = text
        .found(&outline, parts)
        .map_err(|reason| Refusal::TargetFileNotRead { file: text.file.clone(), reason })?;
    Ok((found, gaps))
}

fn may_declare(format: Format, source: &str, name: &str) -> bool {
    spells(source, name)
        || match format.language_name() {
            code_contract::LanguageName::Json | code_contract::LanguageName::Yaml => source.contains('\\'),
            code_contract::LanguageName::Markdown => true,
            _ => false,
        }
}

pub(super) fn parse_gap(format: Format, file: &WorkspacePath, failure: ParseFailure) -> Gap {
    match failure {
        ParseFailure::Syntax => Gap::UnparsedFile { file: file.clone(), origin: format.origin() },
        ParseFailure::UnknownSqlDialect(dialect) => Gap::UnknownSqlDialect {
            file: file.clone(),
            dialect: dialect.map(|name| ait_core::redact::redact(&name).text().to_owned()),
        },
    }
}
