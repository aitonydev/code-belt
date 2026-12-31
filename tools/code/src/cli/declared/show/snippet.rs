//! The text of a snippet answer: the language of the snippet, then each declaration with its lines,
//! its name and its head, and its members under it.

use ait_cli::count_noun as count;
use code_contract::{Gap, SnippetDeclaration, SnippetOutline};

use super::gap_count;
use crate::cli::text::line;

/// The text of a snippet answer, with the state word and the gap count on its first line.
pub(super) fn snippet_text(state: &str, outline: &SnippetOutline, gaps: &[Gap]) -> String {
    let mut text = String::new();
    line(
        &mut text,
        &format!(
            "{state}: {} snippet · {} at the top level{}",
            outline.language.name(),
            count(outline.declarations.len(), "declaration"),
            gap_count(gaps),
        ),
    );
    line(&mut text, "each declaration: lines · name · its head");
    for declaration in &outline.declarations {
        member_lines(&mut text, declaration, 1);
    }
    text
}

fn member_lines(text: &mut String, declaration: &SnippetDeclaration, depth: usize) {
    line(
        text,
        &format!(
            "{}{}-{}  {}  {}",
            "  ".repeat(depth),
            declaration.lines.first,
            declaration.lines.last,
            declaration.name,
            declaration.signature,
        ),
    );
    for member in &declaration.members {
        member_lines(text, member, depth + 1);
    }
}
