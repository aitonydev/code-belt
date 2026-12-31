//! The edit of a replacement: the declaration's syntax node, with the doc comments and attributes
//! attached above it, replaced by the new text. The new text must parse, declare exactly one item,
//! and leave the file parsing. Nothing here touches the disk.

use code_contract::{ChangeRefusal, Edit, Refusal, Span, SymbolName, WorkspacePath};

use super::refused;
use crate::shown::Text;
use crate::syntax;
use crate::workspace::Occurrence;

/// The edit that replaces one declaration, with the span it removes and the span the new text takes.
pub(crate) struct Replacing {
    pub(crate) edit: Edit,
    pub(crate) old: Span,
    pub(crate) new: Span,
}

/// Plans the edit that replaces the declaration `declaration` of `name` in `text` by `new_text`.
/// Each refusal names what is wrong with the text.
pub(crate) fn replacing(
    text: &str,
    file: &WorkspacePath,
    name: &SymbolName,
    declaration: &Occurrence,
    new_text: &str,
) -> Result<Replacing, Refusal> {
    if new_text.trim().is_empty() {
        return Err(refused(ChangeRefusal::ReplacementEmpty {}));
    }
    let member = declares_one_item(new_text, file)?.member;
    let node = declaration_node(text, file, name, declaration)?;
    takes_only(text, file, name, declaration)?;
    let placed = placed(text, file, &node, new_text.trim_end_matches(['\n', '\r']));
    let new_text = placed.as_str();
    let after = splice(text, &node, new_text);
    let kept = !member || keeps_the_declarations(text, file, &node, new_text);
    if !kept || !syntax::parses_cleanly(&after, file) {
        return Err(not_parsed(
            "the file does not parse with the new text in its place",
        ));
    }
    let not_read = |reason: String| Refusal::TargetFileNotRead { file: file.clone(), reason };
    let old = Text::new(file, text)
        .span(node.start, node.end)
        .map_err(not_read)?;
    let new = Text::new(file, &after)
        .span(node.start, node.start + new_text.len())
        .map_err(not_read)?;
    Ok(Replacing { edit: Edit { span: old.clone().into(), new_text: new_text.to_owned() }, old, new })
}

pub(crate) fn declaration_node(
    text: &str,
    file: &WorkspacePath,
    name: &SymbolName,
    declaration: &Occurrence,
) -> Result<std::ops::Range<usize>, Refusal> {
    syntax::declaration_span(text, file, declaration.start_byte)
        .ok_or_else(|| refused(ChangeRefusal::TargetNotOutlined { name: name.to_string() }))
}

/// Refuses a change of the whole of a declaration that declares other names too.
pub(super) fn takes_only(text: &str, file: &WorkspacePath, name: &SymbolName, declaration: &Occurrence) -> Result<(), Refusal> {
    let Some((_, others)) = syntax::declared_beside(text, file, declaration.start_byte) else {
        return Ok(());
    };
    let name = name.to_string();
    Err(refused(ChangeRefusal::SharedDeclaration {
        name,
        others,
        used: Vec::new(),
    }))
}

/// The new text parses, and declares exactly one item.
fn declares_one_item(new_text: &str, file: &WorkspacePath) -> Result<syntax::Alone, Refusal> {
    let declared = syntax::declared_alone(new_text, file).ok_or_else(|| not_parsed("the new text has a syntax error"))?;
    if declared.names.len() == 1 {
        Ok(declared)
    } else {
        Err(refused(ChangeRefusal::ReplacementDeclarations {
            declared: declared.names,
        }))
    }
}

fn not_parsed(reason: &str) -> Refusal {
    refused(ChangeRefusal::ReplacementNotParsed { reason: reason.to_owned() })
}

/// Whether `new_text` in place of `node` changes the file's declarations only by the difference
/// between the old declaration's and its own: a body that its indent leaves outside its
/// declaration (Python) adds declarations of its own.
fn keeps_the_declarations(text: &str, file: &WorkspacePath, node: &std::ops::Range<usize>, new_text: &str) -> bool {
    let in_file = |text: &str| syntax::declaration_count(text, file);
    let alone = |text: &str| syntax::declared_alone(text, file).map(|declared| declared.count);
    let before = in_file(text).zip(alone(&text[node.clone()]));
    let after = in_file(&splice(text, node, new_text)).zip(alone(new_text));
    matches!((before, after), (Some((file_before, old)), Some((file_after, new))) if file_after + old == file_before + new)
}

/// The indent of the line on which a declaration starts at `start`; none when code comes before it.
fn indent_of(text: &str, start: usize) -> &str {
    let line = &text[text[..start].rfind('\n').map_or(0, |at| at + 1)..start];
    if line.trim().is_empty() { line } else { "" }
}

fn by_tabs(text: &str) -> bool {
    text.lines().any(|line| line.starts_with('\t'))
}

/// One leading space is the margin of a block comment, not an indent.
fn by_spaces(text: &str) -> bool {
    !by_tabs(text) && text.lines().any(|line| line.starts_with("  "))
}

/// The new text as it stands in place of `node`: as written when its lines already have the indent
/// of the declaration and the file keeps its other declarations, and indented anew when not.
fn placed(text: &str, file: &WorkspacePath, node: &std::ops::Range<usize>, written: &str) -> String {
    let indent = indent_of(text, node.start);
    let tabs = by_tabs(&text[node.start - indent.len()..node.end]);
    let pasted = !(tabs && by_spaces(written))
        && written
            .lines()
            .skip(1)
            .all(|line| line.trim().is_empty() || line.starts_with(indent));
    if pasted && keeps_the_declarations(text, file, node, written) {
        written.to_owned()
    } else {
        indented_by(indent, tabs, written)
    }
}

/// The new text for a declaration whose line has `indent`. The text is read as written at the left
/// margin: the indent that all its lines share goes, and each line after the first takes `indent`,
/// which Python reads as syntax.
pub(super) fn indented(indent: &str, written: &str) -> String {
    indented_by(indent, indent.contains('\t'), written)
}

/// The text at `indent`, as [`indented`] places it, in a file whose blocks are indented by `tabs`
/// or by spaces. The indent of a declaration at the margin does not tell which.
fn indented_by(indent: &str, tabs: bool, written: &str) -> String {
    let leading = |line: &str| line.len() - line.trim_start().len();
    let shared = written
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(leading)
        .min()
        .unwrap_or(0);
    let lines: Vec<&str> = written
        .lines()
        .map(|line| line.get(shared..).unwrap_or_else(|| line.trim_start()))
        .collect();
    let level = lines
        .iter()
        // The lines of a block comment stand one space in, which is no level.
        .filter(|line| !line.trim_start().starts_with('*'))
        .map(|line| leading(line))
        .filter(|&width| width > 0)
        .min()
        .unwrap_or(4);
    let mut placed = lines.first().copied().unwrap_or_default().to_owned();
    for line in lines.iter().skip(1).copied() {
        placed.push('\n');
        if !line.is_empty() {
            let width = leading(line);
            placed.push_str(indent);
            placed.push_str(&in_kind_of(tabs, &line[..width], level));
            placed.push_str(&line[width..]);
        }
    }
    placed
}

/// An indent of the text in the kind of indent the file uses: in a file indented by tabs, each
/// `level` of the text's spaces becomes a tab, so the file keeps one kind.
fn in_kind_of(tabs: bool, own: &str, level: usize) -> String {
    if !tabs || own.contains('\t') {
        return own.to_owned();
    }
    let mut converted = "\t".repeat(own.len() / level);
    converted.push_str(&" ".repeat(own.len() % level));
    converted
}

/// The text of the file with the bytes of `node` replaced by `new_text`.
fn splice(text: &str, node: &std::ops::Range<usize>, new_text: &str) -> String {
    let mut after = String::with_capacity(text.len() + new_text.len());
    after.push_str(&text[..node.start]);
    after.push_str(new_text);
    after.push_str(&text[node.end..]);
    after
}

#[cfg(test)]
#[path = "replace_tests.rs"]
mod tests;
