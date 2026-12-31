//! The text of a file answer: the outline of the file, the inlined meaning of each declaration that
//! fits the budget, and the call that gives the rest when some did not fit.

use ait_cli::count_noun as count;
use code_contract::{
    FileOutline, Freshness, Gap, Imported, InlinedDeclaration, InlinedMeaning, InlinedReference, Next, SchemaFinding,
    SchemaSeverity, SymbolName,
};

use super::{freshness_words, gap_count, member_lines};
use crate::cli::text::{ROLES, line, next, role_word, section};

/// The text of a file answer, with the state word and the gaps that the caller prints after it.
pub(super) fn file_text(
    state: &str,
    outline: &FileOutline,
    meaning: &[InlinedDeclaration],
    validation: &[SchemaFinding],
    rest: Option<&Next>,
    gaps: &[Gap],
) -> String {
    let mut text = String::new();
    line(
        &mut text,
        &format!(
            "{state}: {} · {} at the top level · {} · {}{}",
            outline.file,
            count(outline.declarations.len(), "declaration"),
            count(outline.imports.len(), "imported name"),
            count(outline.re_exports.len(), "re-exported name"),
            gap_count(gaps),
        ),
    );
    line(
        &mut text,
        "each declaration: line:column · name · kind · lines · its head",
    );
    section(
        &mut text,
        "imports:",
        outline.imports.iter().map(import_line),
    );
    if !outline.declarations.is_empty() {
        line(&mut text, "declarations:");
        for outlined in &outline.declarations {
            member_lines(&mut text, outlined, 1);
        }
    }
    section(
        &mut text,
        "re-exports:",
        outline
            .re_exports
            .iter()
            .map(|it| format!("  {}  {} from {}", it.span.start(), it.name, it.from)),
    );
    meaning_lines(&mut text, meaning);
    validation_lines(&mut text, validation);
    if let Some(rest) = rest {
        next(&mut text, rest);
    }
    text
}

fn validation_lines(text: &mut String, validation: &[SchemaFinding]) {
    if validation.is_empty() {
        return;
    }
    section(
        text,
        "schema validation:",
        validation.iter().map(|finding| {
            format!(
                "  {}  {}  {}",
                finding.span,
                severity_word(finding.severity),
                finding.message.replace(['\r', '\n'], " ")
            )
        }),
    );
}

const fn severity_word(severity: SchemaSeverity) -> &'static str {
    match severity {
        SchemaSeverity::Error => "error",
        SchemaSeverity::Warning => "warning",
        SchemaSeverity::Information => "information",
        SchemaSeverity::Hint => "hint",
        SchemaSeverity::Unknown => "unknown severity",
    }
}

/// The inlined meaning of each declaration, under one heading; nothing when there is none.
pub(super) fn meaning_lines(text: &mut String, meaning: &[InlinedDeclaration]) {
    if meaning.is_empty() {
        return;
    }
    line(text, "meaning of each declaration, from the index:");
    for inlined in meaning {
        write_meaning(text, &inlined.name, &inlined.meaning);
    }
}

/// One declaration with its freshness, the program that gave the meaning, its places by role of
/// file, and its implementations.
pub(in crate::cli::declared) fn write_meaning(text: &mut String, name: &SymbolName, meaning: &InlinedMeaning) {
    let InlinedMeaning { freshness, references, implementations, origin } = meaning;
    let origin = origin
        .as_ref()
        .map_or_else(String::new, |origin| format!(" · from {origin}"));
    line(
        text,
        &format!("  {} · {}{origin}", name, freshness_words(freshness)),
    );
    if let Freshness::Stale { changed, .. } = freshness {
        section(
            text,
            "    changed inputs:",
            changed.iter().map(|path| format!("      {path}")),
        );
    }
    for role in ROLES {
        let held: Vec<&InlinedReference> = references
            .iter()
            .filter(|reference| reference.role == role)
            .collect();
        if held.is_empty() {
            continue;
        }
        line(
            text,
            &format!(
                "    references in {} files: {}",
                role_word(role),
                count(held.len(), "place")
            ),
        );
        for reference in held {
            line(
                text,
                &format!(
                    "      {}  {}",
                    reference.span,
                    holder_words(reference.holder.as_ref())
                ),
            );
        }
    }
    section(
        text,
        "    implementations:",
        implementations.iter().map(|span| format!("      {span}")),
    );
}

/// Where a place sits: in a named declaration, or at the top level of its file.
fn holder_words(holder: Option<&SymbolName>) -> String {
    holder.map_or_else(
        || "at the top level of the file".to_owned(),
        |name| format!("in {name}"),
    )
}

/// One imported name: `1:10  other as renamed from ./named`.
fn import_line(import: &Imported) -> String {
    let imported = import
        .imported
        .as_ref()
        .map_or_else(String::new, |name| format!("{name} as "));
    let kind = if import.type_only {
        " (types only)"
    } else {
        ""
    };
    format!(
        "  {}  {imported}{} from {}{kind}",
        import.span.start(),
        import.local,
        import.from
    )
}
