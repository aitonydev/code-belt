//! The block form of a batch on standard input, so that code in an edit needs no escaping:
//!
//! ```text
//! <<<<<<< swap src/lib.rs count=2
//! old text
//! =======
//! new text
//! >>>>>>>
//! <<<<<<< after src/lib.rs#Mailer.send
//! fn flush() {}
//! >>>>>>>
//! end 2
//! ```
//!
//! A fence is a run of four or more `<`, `=` or `>`, and every block of one input uses one length.
//! A body ends at the first line that is exactly the closing fence, a swap has exactly one line
//! that is the separator, and the input ends with `end N`, the number of its blocks. So a body that
//! holds a fence of the input's own length is refused rather than read as something else: a closer
//! in a body leaves more blocks than `N`, and a second separator in a swap is named. The writer
//! then takes a longer fence.

use std::iter::Peekable;
use std::num::NonZeroU32;
use std::str::Lines;

use code_contract::{BatchEdit, Selector, WorkspacePath};

use super::parse::{scope, symbol};

/// The shortest fence that opens a block.
const SHORTEST_FENCE: usize = 4;

/// The edits that the block form holds, or why it does not read, with the line.
pub(crate) fn edits(input: &str) -> Result<Vec<BatchEdit>, String> {
    let mut lines = Numbered { lines: input.lines().peekable(), at: 0 };
    let mut fence = None;
    let mut edits = Vec::new();
    while let Some(line) = lines.next_that_holds() {
        if let Some(count) = line.strip_prefix("end ") {
            return ended(&mut lines, count, edits);
        }
        let opener = Opener::read(line, lines.at)?;
        opener.keeps(&mut fence)?;
        let body = lines.body(&opener)?;
        edits.push(edit(&opener, &body)?);
    }
    Err("the input stops without its last line, `end N` with the number of blocks, so it may be cut off".to_owned())
}

/// The edits, when `end N` counts them and nothing follows it.
fn ended(lines: &mut Numbered<'_>, count: &str, edits: Vec<BatchEdit>) -> Result<Vec<BatchEdit>, String> {
    let at = lines.at;
    if lines.next_that_holds().is_some() {
        return Err(format!(
            "line {}: text follows `end`; `end N` is the last line. A body that holds the closing fence also ends early: take a longer fence",
            lines.at
        ));
    }
    let declared: usize = count
        .trim()
        .parse()
        .map_err(|_| format!("line {at}: `end {count}` needs the number of blocks"))?;
    if declared == edits.len() {
        Ok(edits)
    } else {
        Err(format!(
            "line {at}: `end {declared}`, but the input holds {} blocks. Correct the number, or take a longer fence when a body holds the closing fence",
            edits.len()
        ))
    }
}

/// The lines of the input, with the number of the last one read.
struct Numbered<'a> {
    lines: Peekable<Lines<'a>>,
    at: usize,
}

impl<'a> Numbered<'a> {
    fn next(&mut self) -> Option<&'a str> {
        let line = self.lines.next()?;
        self.at += 1;
        Some(line)
    }

    fn next_that_holds(&mut self) -> Option<&'a str> {
        std::iter::from_fn(|| self.next()).find(|line| !line.trim().is_empty())
    }

    /// The lines of a block, up to the closing fence. A line that opens a block of the same fence
    /// shows a block that was never closed.
    fn body(&mut self, opener: &Opener<'_>) -> Result<Vec<&'a str>, String> {
        let (closer, next_opener) = (opener.run('>'), format!("{} ", opener.run('<')));
        let mut body = Vec::new();
        while let Some(line) = self.next() {
            if line == closer {
                return Ok(body);
            }
            if line.starts_with(&next_opener) {
                return Err(format!(
                    "line {}: a block opens while the block of line {} is not closed. Close it with `{closer}`, or take a longer fence when a body holds this line",
                    self.at, opener.at
                ));
            }
            body.push(line);
        }
        Err(format!(
            "line {}: this block has no closing line `{closer}`",
            opener.at
        ))
    }
}

/// The first line of a block: its fence, its verb, its target and its options.
struct Opener<'a> {
    at: usize,
    fence: usize,
    verb: &'a str,
    target: &'a str,
    count: Option<NonZeroU32>,
    line: Option<NonZeroU32>,
}

impl<'a> Opener<'a> {
    fn read(line: &'a str, at: usize) -> Result<Self, String> {
        let fence = line.len() - line.trim_start_matches('<').len();
        let words = line.get(fence..).and_then(|rest| rest.strip_prefix(' '));
        let Some((verb, rest)) = words
            .filter(|_| fence >= SHORTEST_FENCE)
            .and_then(|words| words.trim().split_once(' '))
        else {
            return Err(format!(
                "line {at}: expected a block, written `<<<<<<< verb target`, or the last line `end N`"
            ));
        };
        let mut opener = Self { at, fence, verb, target: rest.trim(), count: None, line: None };
        opener.take_options()?;
        Ok(opener)
    }

    /// Takes `count=N` and `line=N` from the end of the target.
    fn take_options(&mut self) -> Result<(), String> {
        while let Some((rest, option)) = self.target.rsplit_once(' ') {
            let Some((name, value)) = option.split_once('=') else {
                break;
            };
            let place = match name {
                "count" => &mut self.count,
                "line" => &mut self.line,
                _ => break,
            };
            let value = value
                .parse()
                .map_err(|_| format!("line {}: `{option}` needs a number from 1", self.at))?;
            *place = Some(value);
            self.target = rest.trim_end();
        }
        Ok(())
    }

    /// Every block of one input uses the fence of its first.
    fn keeps(&self, fence: &mut Option<usize>) -> Result<(), String> {
        let first = *fence.get_or_insert(self.fence);
        if first == self.fence {
            Ok(())
        } else {
            Err(format!(
                "line {}: this block's fence has {} characters and the first has {first}; one input uses one length",
                self.at, self.fence
            ))
        }
    }

    fn run(&self, mark: char) -> String {
        std::iter::repeat_n(mark, self.fence).collect()
    }

    fn fault(&self, reason: &str) -> String {
        format!("line {}: {reason}", self.at)
    }

    /// An option that the verb does not take.
    fn refuse_options(&self, count: bool, line: bool) -> Result<(), String> {
        if !count && self.count.is_some() {
            return Err(self.fault(&format!("`{}` takes no count=", self.verb)));
        }
        if !line && self.line.is_some() {
            return Err(self.fault(&format!("`{}` takes no line=", self.verb)));
        }
        Ok(())
    }

    fn file(&self) -> Result<WorkspacePath, String> {
        scope(self.target).map_err(|reason| self.fault(&reason))
    }

    fn declaration(&self) -> Result<Selector, String> {
        self.refuse_options(false, true)?;
        let symbol = symbol(self.target).map_err(|reason| self.fault(&reason))?;
        Ok(symbol.at(self.line))
    }
}

/// The edit of a declaration that a verb makes, with its body as the text.
type OfDeclaration = fn(Selector, String) -> BatchEdit;

const DECLARED: [(&str, OfDeclaration); 3] = [
    ("replace", |target, text| BatchEdit::Replace {
        target,
        text,
    }),
    ("before", |target, text| BatchEdit::InsertBefore {
        target,
        text,
    }),
    ("after", |target, text| BatchEdit::InsertAfter {
        target,
        text,
    }),
];

/// The edit that one block holds.
fn edit(opener: &Opener<'_>, body: &[&str]) -> Result<BatchEdit, String> {
    if let Some((_, made)) = DECLARED.iter().find(|(verb, _)| *verb == opener.verb) {
        return Ok(made(opener.declaration()?, body.join("\n")));
    }
    match opener.verb {
        "swap" => swap(opener, body),
        "create" => create(opener, body),
        "delete" => delete(opener, body),
        verb => Err(opener.fault(&format!(
            "`{verb}` is no verb: take swap, replace, before, after, create or delete"
        ))),
    }
}

/// A new file: each line of its body ends with its line end.
fn create(opener: &Opener<'_>, body: &[&str]) -> Result<BatchEdit, String> {
    opener.refuse_options(false, false)?;
    let contents = body.iter().flat_map(|line| [*line, "\n"]).collect();
    Ok(BatchEdit::Create { file: opener.file()?, contents })
}

fn delete(opener: &Opener<'_>, body: &[&str]) -> Result<BatchEdit, String> {
    opener.refuse_options(false, false)?;
    if !body.is_empty() {
        return Err(opener.fault("`delete` takes no body"));
    }
    Ok(BatchEdit::Delete { file: opener.file()? })
}

/// A swap: the old text above the one separator, the new text below it. Nothing below it removes
/// the lines above, so a blank last line there takes its line end too.
fn swap(opener: &Opener<'_>, body: &[&str]) -> Result<BatchEdit, String> {
    opener.refuse_options(true, false)?;
    let separator = opener.run('=');
    let mut parts = body.split(|line| *line == separator);
    let (Some(old), Some(new), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(opener.fault(&format!(
            "`swap` needs exactly one line `{separator}` between the old text and the new; take a longer fence when the text holds one"
        )));
    };
    let (mut old, new) = (old.join("\n"), new.join("\n"));
    if new.is_empty() && old.ends_with('\n') {
        old.push('\n');
    }
    Ok(BatchEdit::Swap { file: opener.file()?, old, new, count: opener.count })
}

#[cfg(test)]
#[path = "batch_form_tests.rs"]
mod tests;
