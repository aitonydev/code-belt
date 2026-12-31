//! A reStructuredText block, as Sphinx reads an `eval-rst` fence of `MyST`. Prose declares nothing; code
//! is read only in the directives that hold it, and a directive or literal block whose content Code Belt
//! cannot read is named as unread.

use std::ops::Range;

use super::{Document, Unread, code_blocks};

/// What the body of a directive holds: code in a fixed language, code in the language its argument
/// names, or more reStructuredText.
#[derive(Clone, Copy)]
enum Body {
    Code(&'static str),
    CodeNamedByArgument,
    Text,
}

const DIRECTIVES: [(&str, Body); 40] = [
    ("click:example", Body::Code("python")),
    ("click:run", Body::Code("python")),
    ("testcode", Body::Code("python")),
    ("testsetup", Body::Code("python")),
    ("testcleanup", Body::Code("python")),
    ("doctest", Body::Code("pycon")),
    ("code-block", Body::CodeNamedByArgument),
    ("code", Body::CodeNamedByArgument),
    ("sourcecode", Body::CodeNamedByArgument),
    ("autofunction", Body::Text),
    ("autoclass", Body::Text),
    ("autoexception", Body::Text),
    ("autodata", Body::Text),
    ("automodule", Body::Text),
    ("automethod", Body::Text),
    ("autoattribute", Body::Text),
    ("currentmodule", Body::Text),
    ("module", Body::Text),
    ("function", Body::Text),
    ("class", Body::Text),
    ("method", Body::Text),
    ("attribute", Body::Text),
    ("data", Body::Text),
    ("exception", Body::Text),
    ("tabs", Body::Text),
    ("tab", Body::Text),
    ("group-tab", Body::Text),
    ("note", Body::Text),
    ("caution", Body::Text),
    ("warning", Body::Text),
    ("tip", Body::Text),
    ("important", Body::Text),
    ("hint", Body::Text),
    ("admonition", Body::Text),
    ("seealso", Body::Text),
    ("versionadded", Body::Text),
    ("versionchanged", Body::Text),
    ("deprecated", Body::Text),
    ("list-table", Body::Text),
    ("rubric", Body::Text),
];

struct Line<'a> {
    start: usize,
    text: &'a str,
}

impl Line<'_> {
    fn indent(&self) -> usize {
        self.text.len() - self.text.trim_start().len()
    }

    fn blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    const fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

pub(super) fn read(text: &str) -> Document {
    let lines: Vec<Line<'_>> = text
        .split_inclusive('\n')
        .scan(0, |start, line| {
            let at = *start;
            *start += line.len();
            Some(Line { start: at, text: line.trim_end_matches(['\n', '\r']) })
        })
        .collect();
    let mut document = Document::default();
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        let end = block_end(&lines, index);
        let block = lines.get(index + 1..end).unwrap_or_default();
        let at = line.start..block.last().unwrap_or(line).end();
        index = match opening(line.text, block) {
            Ok(None) => index + 1,
            Ok(Some(label)) => {
                code(block, label, at, &mut document);
                end
            }
            Err(what) => {
                document
                    .unread
                    .push(Unread { at, reason: format!("Code Belt cannot read {what} of reStructuredText") });
                end
            }
        };
    }
    document
}

/// What the line that opens a block starts: the label of the code it holds, `None` for text, or why
/// it cannot be read.
fn opening<'a>(text: &'a str, block: &[Line<'_>]) -> Result<Option<&'a str>, &'static str> {
    let content = text.trim_start();
    match content
        .strip_prefix(".. ")
        .and_then(|rest| rest.split_once("::"))
    {
        Some((name, argument)) => directive(name, argument.trim()),
        None if content.ends_with("::") && !block.is_empty() => Err("a literal block"),
        None => Ok(None),
    }
}

fn directive<'a>(name: &str, argument: &'a str) -> Result<Option<&'a str>, &'static str> {
    let body = DIRECTIVES
        .iter()
        .find_map(|(known, body)| (*known == name).then_some(*body))
        .ok_or("a directive it does not know")?;
    match body {
        Body::Code(label) => Ok(Some(label)),
        Body::CodeNamedByArgument => code_blocks::grammar(argument)
            .map(|_| Some(argument))
            .ok_or("a code block in an unknown language"),
        Body::Text => Ok(None),
    }
}

/// The index after the last line indented under the line at `index`.
fn block_end(lines: &[Line<'_>], index: usize) -> usize {
    let indent = lines.get(index).map_or(0, Line::indent);
    let after = lines.get(index + 1..).unwrap_or_default();
    let inside = after
        .iter()
        .take_while(|line| line.blank() || line.indent() > indent)
        .count();
    let trailing = after
        .iter()
        .take(inside)
        .rev()
        .take_while(|line| line.blank())
        .count();
    index + 1 + inside - trailing
}

/// Reads the body of a code directive, after its options, without its indentation, and places what
/// it declares at the bytes of the block.
fn code(block: &[Line<'_>], label: &str, at: Range<usize>, document: &mut Document) {
    let options = block
        .iter()
        .take_while(|line| !line.blank() && line.text.trim_start().starts_with(':'))
        .count();
    let body = block.get(options..).unwrap_or_default();
    let indent = body
        .iter()
        .filter(|line| !line.blank())
        .map(Line::indent)
        .min()
        .unwrap_or(0);
    let mut source = String::new();
    let mut places = Vec::new();
    for line in body {
        let kept = line.text.get(indent..).unwrap_or("");
        places.push((source.len(), line.end() - kept.len()));
        source.push_str(kept);
        source.push('\n');
    }
    let place = |offset: usize| {
        let line = places
            .partition_point(|(start, _)| *start <= offset)
            .saturating_sub(1);
        places
            .get(line)
            .map_or(offset, |(start, original)| original + (offset - start))
    };
    let replace = |range: &mut Range<usize>| *range = place(range.start)..place(range.end);
    let read = code_blocks::grammar(label)
        .ok_or(super::ParseFailure::Syntax)
        .and_then(|grammar| code_blocks::read(&source, &grammar, label));
    let Ok(read) = read else {
        let reason = format!("Code Belt could not parse the embedded {label} source");
        document.unread.push(Unread { at, reason });
        return;
    };
    document
        .items
        .extend(read.items.into_iter().map(|mut item| {
            replace(&mut item.at);
            replace(&mut item.extent);
            item
        }));
    document
        .unread
        .extend(read.unread.into_iter().map(|mut unread| {
            replace(&mut unread.at);
            unread
        }));
}
