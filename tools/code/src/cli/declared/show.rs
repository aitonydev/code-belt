//! The text of `show`: a symbol with the source of each declaration, a file with its outline and the
//! inlined meaning of its declarations, a folder with the outline of its files, or a snippet with the
//! outline of its text. An incomplete answer says `incomplete` on its first line and lists its
//! evidence gaps.

mod file;
pub(super) use file::write_meaning;
mod folder;
mod snippet;

use ait_cli::count_noun as count;
use ait_core::Outcome;
use code_contract::{
    Freshness, Gap, HierarchyKind, HierarchyType, Outlined, ShowAnswer, ShowOutcome, ShownSymbol, SymbolName, TypeHierarchy,
};

use crate::cli::declared::about::about;
use crate::cli::text::{gap_lines, line, section, without_answer};

/// The text of one `show`.
pub(crate) fn show(outcome: &ShowOutcome) -> String {
    match outcome {
        Outcome::Answered { value, .. } => answer_text("answered", value, &[]),
        Outcome::Incomplete { value, coverage } => answer_text("incomplete", value, coverage.gaps()),
        Outcome::Refused { .. } | Outcome::Unavailable { .. } | Outcome::Cancelled {} => without_answer(outcome),
    }
}

/// The text of an answer with its state word, and its gaps under their heading.
fn answer_text(state: &str, answer: &ShowAnswer, gaps: &[Gap]) -> String {
    let mut text = match answer {
        ShowAnswer::Symbol { symbol } => symbol_text(state, symbol, gaps),
        ShowAnswer::File { outline, meaning, validation, next } => {
            file::file_text(state, outline, meaning, validation, next.as_ref(), gaps)
        }
        ShowAnswer::Folder { folder, entries, next } => folder::folder_text(state, folder, entries, next.as_ref(), gaps),
        ShowAnswer::Hierarchy { symbol, hierarchy } => hierarchy_text(state, symbol, hierarchy.as_ref()),
        ShowAnswer::Snippet { outline } => snippet::snippet_text(state, outline, gaps),
    };
    gap_lines(&mut text, gaps);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

/// The text of a type hierarchy. A hierarchy that the provider did not give names no list.
fn hierarchy_text(state: &str, symbol: &SymbolName, hierarchy: Option<&TypeHierarchy>) -> String {
    let mut text = String::new();
    match hierarchy {
        None => line(
            &mut text,
            &format!("{state}: {symbol} · the type hierarchy is not offered"),
        ),
        Some(hierarchy) => {
            line(
                &mut text,
                &format!(
                    "{state}: {symbol} · {} · {}",
                    count(hierarchy.supertypes.len(), "supertype"),
                    count(hierarchy.subtypes.len(), "subtype"),
                ),
            );
            section(
                &mut text,
                "supertypes:",
                hierarchy.supertypes.iter().map(type_line),
            );
            section(
                &mut text,
                "subtypes:",
                hierarchy.subtypes.iter().map(type_line),
            );
        }
    }
    text
}

fn type_line(item: &HierarchyType) -> String {
    format!("  {}  {} {}", item.span, kind_word(item.kind), item.name)
}

const fn kind_word(kind: HierarchyKind) -> &'static str {
    match kind {
        HierarchyKind::Class => "class",
        HierarchyKind::Interface => "interface",
        HierarchyKind::Struct => "struct",
        HierarchyKind::Enum => "enum",
        HierarchyKind::Other => "other",
    }
}

/// The source text of one `show` does not change: it is the one place where a treatment of
/// printed source would stand. The text comes already redacted from code-internal.
fn source_text(source: &str) -> String {
    source.to_owned()
}

fn symbol_text(state: &str, symbol: &ShownSymbol, gaps: &[Gap]) -> String {
    let mut text = String::new();
    line(
        &mut text,
        &format!(
            "{state}: {} · {}{}",
            symbol.name,
            count(symbol.declarations.len(), "declaration"),
            gap_count(gaps)
        ),
    );
    for sourced in &symbol.declarations {
        let declaration = &sourced.declaration;
        line(
            &mut text,
            &format!("{}  {}", declaration.span, about(declaration)),
        );
        line(&mut text, &source_text(&sourced.source));
    }
    text
}

/// The count of evidence gaps that an incomplete answer names on its first line; none for an
/// answer that has no gap.
fn gap_count(gaps: &[Gap]) -> String {
    if gaps.is_empty() {
        String::new()
    } else {
        format!(" · {}", count(gaps.len(), "evidence gap"))
    }
}

/// The word of the freshness of a fact: `live`, `fresh`, `stale` with the number of files that
/// changed, or `pending` when the index does not hold the fact yet.
fn freshness_words(freshness: &Freshness) -> String {
    match freshness {
        Freshness::Live {} => "live".to_owned(),
        Freshness::Fresh { .. } => "fresh".to_owned(),
        Freshness::Stale { changed, .. } => {
            format!("stale ({} changed)", count(changed.len(), "file"))
        }
        Freshness::Pending {} => "pending".to_owned(),
    }
}

/// One top-level declaration and its nested members, each indented by its depth.
fn member_lines(text: &mut String, outlined: &Outlined, depth: usize) {
    let declaration = &outlined.declaration;
    let name = outlined.name.parts().last().map_or("", String::as_str);
    line(
        text,
        &format!(
            "{}{}  {name}  {}",
            "  ".repeat(depth),
            declaration.span.start(),
            about(declaration)
        ),
    );
    for member in &outlined.members {
        member_lines(text, member, depth + 1);
    }
}

#[cfg(test)]
#[path = "show_tests.rs"]
mod tests;
