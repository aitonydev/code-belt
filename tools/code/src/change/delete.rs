//! The edit of a deletion: remove the selected declaration's syntax node and attached comments. A
//! Python body left with no statement gets `pass`.

use std::ops::Range;
use std::path::Path;

use code_contract::{ChangeRefusal, Edit, Refusal, SymbolName, WorkspacePath};

use super::replace::takes_only;
use super::{declaration_node, refused};
use crate::provider::Language;
use crate::shown::Text;
use crate::syntax;
use crate::workspace::Occurrence;

pub(crate) struct Deleting {
    pub(crate) edit: Edit,
}

pub(crate) fn deleting(
    text: &str,
    file: &WorkspacePath,
    name: &SymbolName,
    declaration: &Occurrence,
) -> Result<Deleting, Refusal> {
    let node = declaration_node(text, file, name, declaration)?;
    takes_only(text, file, name, declaration)?;
    let node = syntax::go_deleted_span(text, file, declaration.start_byte, &node).unwrap_or(node);
    let mut new_text = "";
    let mut after = splice(text, &node, new_text);
    if Language::of(Path::new(file.as_str())) == Some(Language::Python) && syntax::python::has_empty_block(&after) {
        new_text = "pass";
        after = splice(text, &node, new_text);
    }
    if !syntax::parses_cleanly(&after, file) {
        return Err(refused(ChangeRefusal::ReplacementNotParsed {
            reason: "the file does not parse after deleting the declaration".to_owned(),
        }));
    }
    let removed = if new_text.is_empty() {
        with_its_lines(text, &node)
    } else {
        node
    };
    let old = Text::new(file, text)
        .span(removed.start, removed.end)
        .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })?;
    Ok(Deleting { edit: Edit { span: old.into(), new_text: new_text.to_owned() } })
}

/// The declaration with the lines that only it holds and the blank lines that parted it from a
/// neighbour, so that the ones left are what stood before it. The last declaration of its block
/// takes the blank lines above it, and any other the ones below. A declaration that shares a line
/// with other code takes nothing more than itself.
fn with_its_lines(text: &str, node: &Range<usize>) -> Range<usize> {
    let indent_of = |line: &str| line.len() - line.trim_start().len();
    let start = text[..node.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[node.end..]
        .find('\n')
        .map_or(text.len(), |at| node.end + at + 1);
    let indent = &text[start..node.start];
    if ![indent, &text[node.end..end]]
        .iter()
        .all(|part| part.trim().is_empty())
    {
        return node.clone();
    }
    let above = blank_bytes(text[..start].split_inclusive('\n').rev());
    let closes = |line: Option<&str>| line.is_none_or(|line| indent_of(line) < indent.len());
    if closes(text[end..].lines().find(|line| !line.trim().is_empty())) {
        return start - above..end;
    }
    let is_first = closes(text[..start].lines().next_back());
    let below = if above > 0 || is_first {
        blank_bytes(text[end..].split_inclusive('\n'))
    } else {
        0
    };
    start..end + below
}

/// How many bytes the blank lines at the front of `lines` hold.
fn blank_bytes<'t>(lines: impl Iterator<Item = &'t str>) -> usize {
    lines
        .take_while(|line| line.trim().is_empty())
        .map(str::len)
        .sum()
}

fn splice(text: &str, node: &Range<usize>, new_text: &str) -> String {
    [&text[..node.start], new_text, &text[node.end..]].concat()
}

#[cfg(test)]
#[path = "delete_tests.rs"]
mod tests;
