//! The declarations of a file whose syntax reader gives an outline but no tokens: Python, Go,
//! Java and Ruby. Words stand for tokens, so a change of spacing alone changes no declaration.

use std::ops::Range;

use code_contract::SymbolName;

use super::{Item, Shape, Written, item_at, tokens_hash};
use crate::syntax::outline;

pub(super) fn items(input: &Written<'_>) -> Option<Vec<Item>> {
    let outline = outline::outline(input.text, input.file)?;
    let words = words(input.text);
    outline
        .walk()
        .into_iter()
        .map(|(name, item)| {
            let (start, end) = item.node;
            let head = input.text[item.end..end]
                .find('\n')
                .map_or(end, |offset| item.end + offset);
            let name = SymbolName::new(name.into_iter().map(str::to_owned).collect()).ok()?;
            let signature = tokens_hash(input.text, &words, start..head, item.start..item.end, "");
            let body = tokens_hash(input.text, &words, head..end, 0..0, "");
            item_at(
                input,
                name,
                item.start..item.end,
                Shape { signature, body, visibility: item.exported.to_string() },
            )
        })
        .collect()
}

/// The byte ranges of the words of `text`, split at whitespace.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = None;
    for (at, character) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        match (character.is_whitespace(), start) {
            (true, Some(begun)) => {
                words.push(begun..at);
                start = None;
            }
            (false, None) => start = Some(at),
            _ => {}
        }
    }
    words
}
