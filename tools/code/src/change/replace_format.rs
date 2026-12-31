//! The edit of a replacement in a stylesheet or a SQL file. The format's reader names what is
//! replaced: a custom property is its declaration, a class or an id is the rule whose selector names
//! it, and a table is its statement. The new text takes its place, must declare the name there, and
//! must leave no statement unread that the file did not already leave unread.

use std::num::NonZeroU32;
use std::ops::Range;
use std::path::Path;

use code_contract::{ChangeRefusal, Edit, Refusal, Span, SymbolName, WorkspacePath};

use super::refused;
use super::replace::Replacing;
use crate::shown::Text;
use crate::syntax::formats::{Document, Format, Item, Kind, SqlDialect};

/// A target of a replacement in a format file: the file, its text and dialect, and the declaration.
pub(crate) struct FormatTarget<'a> {
    pub(crate) file: &'a WorkspacePath,
    pub(crate) text: &'a str,
    pub(crate) sql: Option<SqlDialect>,
    pub(crate) name: &'a SymbolName,
    pub(crate) line: Option<NonZeroU32>,
}

/// The format of a file whose declarations a replacement may take: a stylesheet or a SQL file.
pub(crate) fn replaced_format(file: &WorkspacePath) -> Option<Format> {
    Format::of(Path::new(file.as_str())).filter(|format| {
        matches!(
            format.language_name(),
            code_contract::LanguageName::Css | code_contract::LanguageName::Sql
        )
    })
}

/// Plans the edit that replaces the declaration of `target` by `new_text`.
pub(crate) fn format_replacing(format: Format, target: &FormatTarget<'_>, new_text: &str) -> Result<Replacing, Refusal> {
    if new_text.trim().is_empty() {
        return Err(refused(ChangeRefusal::ReplacementEmpty {}));
    }
    let FormatTarget { file, text, sql, name, .. } = *target;
    let not_read = |reason: String| Refusal::TargetFileNotRead { file: file.clone(), reason };
    let extent = declared_extent(format, target)?;
    let written = without_kept_semicolon(text, &extent, new_text.trim_end_matches(['\n', '\r']));
    let after = format!("{}{written}{}", &text[..extent.start], &text[extent.end..]);
    let placed = extent.start..extent.start + written.len();
    let declares = format
        .parse_in(&after, sql)
        .is_ok_and(|document| !named(&document, name, |item| within(&placed, &item.at)).is_empty());
    if !declares {
        return Err(not_parsed(&format!(
            "the new text does not declare {name} in its place"
        )));
    }
    if !crate::pattern::parses_cleanly(format.language_name(), file, text, &after) {
        return Err(not_parsed(
            "the file leaves a statement unread with the new text in its place",
        ));
    }
    let old = Text::new(file, text)
        .span(extent.start, extent.end)
        .map_err(not_read)?;
    let new = Text::new(file, &after)
        .span(placed.start, placed.end)
        .map_err(not_read)?;
    Ok(Replacing { edit: Edit { span: old.clone().into(), new_text: written.to_owned() }, old, new })
}

/// The edit that deletes the declaration of `target`: what a replacement would take, with the
/// semicolon that ends it and, when it stands alone on its lines, those lines, so that no stray `;`
/// or blank line is left.
pub(crate) fn format_deleting(format: Format, target: &FormatTarget<'_>) -> Result<Edit, Refusal> {
    let FormatTarget { file, text, .. } = *target;
    let extent = whole_lines(
        text,
        &with_semicolon(text, &declared_extent(format, target)?),
    );
    let after = format!("{}{}", &text[..extent.start], &text[extent.end..]);
    if !crate::pattern::parses_cleanly(format.language_name(), file, text, &after) {
        return Err(refused(ChangeRefusal::RewrittenNotParsed {
            file: file.clone(),
        }));
    }
    let span = Text::new(file, text)
        .span(extent.start, extent.end)
        .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })?;
    Ok(Edit { span: span.into(), new_text: String::new() })
}

/// The bytes that the target's declaration takes, as the format reader reads the file.
fn declared_extent(format: Format, target: &FormatTarget<'_>) -> Result<Range<usize>, Refusal> {
    let document = format
        .parse_in(target.text, target.sql)
        .map_err(|_| Refusal::TargetFileNotRead {
            file: target.file.clone(),
            reason: format!("{} could not read the file", format.origin().program.name),
        })?;
    replaced(&document, target)
}

/// An extent with the semicolon that ends it, when only blank text lies between.
fn with_semicolon(text: &str, extent: &Range<usize>) -> Range<usize> {
    let rest = text.get(extent.end..).unwrap_or_default();
    let blank = rest.len() - rest.trim_start().len();
    let end = if rest.trim_start().starts_with(';') {
        extent.end + blank + 1
    } else {
        extent.end
    };
    extent.start..end
}

/// An extent with the lines it stands on, when nothing else stands on them.
fn whole_lines(text: &str, extent: &Range<usize>) -> Range<usize> {
    let start = text[..extent.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[extent.end..]
        .find('\n')
        .map_or(text.len(), |at| extent.end + at + 1);
    let alone = text[start..extent.start].trim().is_empty() && text[extent.end..end].trim().is_empty();
    if alone { start..end } else { extent.clone() }
}

/// The bytes that a replacement of the target takes: the one declaration of its name (on its line,
/// when one is given), widened for a class or an id to the rule whose selector names it.
fn replaced(document: &Document, target: &FormatTarget<'_>) -> Result<Range<usize>, Refusal> {
    let text = Text::new(target.file, target.text);
    let on_line = |item: &Item| {
        target
            .line
            .is_none_or(|line| text.position(item.at.start).is_ok_and(|at| at.line == line))
    };
    let found = named(document, target.name, on_line);
    match found.as_slice() {
        [] => Err(Refusal::SymbolNotFound { file: target.file.clone(), name: target.name.clone() }),
        [item] => Ok(rule_of(document, item)),
        several => Err(refused(ChangeRefusal::TargetSpansSeveral {
            declarations: several
                .iter()
                .map(|item| text.span(item.at.start, item.at.end))
                .collect::<Result<Vec<Span>, String>>()
                .map_err(|reason| Refusal::TargetFileNotRead { file: target.file.clone(), reason })?,
        })),
    }
}

/// The declarations of the document whose name ends with the parts of `name`, and that `keep` keeps.
fn named<'d>(document: &'d Document, name: &SymbolName, keep: impl Fn(&Item) -> bool) -> Vec<&'d Item> {
    let wanted = name.parts();
    document
        .declarations()
        .into_iter()
        .filter(|(path, item)| {
            path.len() >= wanted.len()
                && path
                    .iter()
                    .rev()
                    .zip(wanted.iter().rev())
                    .all(|(part, wanted)| part == wanted)
                && keep(item)
        })
        .map(|(_, item)| item)
        .collect()
}

/// A class or an id is replaced with the innermost rule whose selector names it; any other
/// declaration is its own extent.
fn rule_of(document: &Document, item: &Item) -> Range<usize> {
    if !matches!(item.kind, Kind::Class | Kind::Id) {
        return item.extent.clone();
    }
    document
        .declarations()
        .into_iter()
        .filter(|(_, rule)| rule.kind == Kind::Selector && within(&rule.extent, &item.at))
        .map(|(_, rule)| rule.extent.clone())
        .min_by_key(ExactSizeIterator::len)
        .unwrap_or_else(|| item.extent.clone())
}

/// The new text without the semicolon that ends it, when the file keeps the one that ends the
/// declaration it replaces.
fn without_kept_semicolon<'t>(text: &str, extent: &Range<usize>, written: &'t str) -> &'t str {
    let kept = text
        .get(extent.end..)
        .is_some_and(|rest| rest.trim_start().starts_with(';'));
    match written.trim_end().strip_suffix(';') {
        Some(statement) if kept => statement,
        _ => written,
    }
}

const fn within(outer: &Range<usize>, inner: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

fn not_parsed(reason: &str) -> Refusal {
    refused(ChangeRefusal::ReplacementNotParsed { reason: reason.to_owned() })
}

#[cfg(test)]
#[path = "replace_format_tests.rs"]
mod tests;
