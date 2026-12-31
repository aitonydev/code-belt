//! The declarations of a TypeScript or JavaScript file: the outline names them, and the Oxc tokens
//! give the text of each part.

use std::ops::Range;

use code_contract::SymbolName;
use oxc::allocator::Allocator;
use oxc::parser::{Parser, config::TokensParserConfig};

use super::{Item, Shape, Written, item_at, tokens_hash};
use crate::syntax::outline;

pub(super) fn items(input: &Written<'_>) -> Option<Vec<Item>> {
    let source_type = crate::syntax::script_type(input.file.as_str())?;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, input.text, source_type)
        .with_config(TokensParserConfig)
        .parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }
    let outline = outline::outline(input.text, input.file)?;
    let tokens: Vec<Range<usize>> = parsed
        .tokens
        .iter()
        .map(|token| usize_of(token.start())..usize_of(token.end()))
        .collect();
    outline
        .walk()
        .into_iter()
        .map(|(name, item)| {
            let (start, end) = item.node;
            let split = head_end(input.text, &tokens, start..end);
            let name = SymbolName::new(name.into_iter().map(str::to_owned).collect()).ok()?;
            let signature = tokens_hash(
                input.text,
                &tokens,
                start..split,
                item.start..item.end,
                "export",
            );
            let body = tokens_hash(input.text, &tokens, split..end, 0..0, "");
            let shape = Shape { signature, body, visibility: item.exported.to_string() };
            item_at(input, name, item.start..item.end, shape)
        })
        .collect()
}

/// The byte where the head of a declaration ends: its first `{` or `=` that is outside every
/// parenthesis and bracket, so a default value in a parameter does not end the head. A declaration
/// with neither ends with its own range.
fn head_end(text: &str, tokens: &[Range<usize>], range: Range<usize>) -> usize {
    let offset = tokens.partition_point(|token| token.start < range.start);
    let mut depth = 0_usize;
    for token in tokens
        .iter()
        .skip(offset)
        .take_while(|token| token.end <= range.end)
    {
        match text.get(token.clone()) {
            Some("(" | "[") => depth += 1,
            Some(")" | "]") => depth = depth.saturating_sub(1),
            Some("{" | "=") if depth == 0 => return token.start,
            _ => {}
        }
    }
    range.end
}

fn usize_of(offset: u32) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}
