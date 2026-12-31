//! Java translates each `\uXXXX` escape before it reads a token, and the grammar reads the escape
//! as written. The two agree where an escape stands inside a string, a character or a comment
//! and makes a character that neither opens nor ends one.

/// The characters an escape can make that would change where a string, a character or a comment
/// begins or ends.
const DELIMITERS: [char; 7] = ['"', '\'', '\\', '\n', '\r', '*', '/'];

/// Whether an escape of `text` could make a token that the grammar does not see. `quoted` says
/// whether the byte at an offset lies inside a string, a character or a comment.
pub(super) fn change_tokens(text: &str, quoted: impl Fn(usize) -> bool) -> bool {
    let bytes = text.as_bytes();
    text.match_indices('\\')
        .map(|(at, _)| at)
        .filter(|at| at.checked_sub(1).and_then(|before| bytes.get(before)) != Some(&b'\\'))
        .any(|start| {
            let run = bytes.get(start..).map_or(0, |rest| {
                rest.iter().take_while(|byte| **byte == b'\\').count()
            });
            let after = start + run;
            let us = bytes.get(after..).map_or(0, |rest| {
                rest.iter().take_while(|byte| **byte == b'u').count()
            });
            let made = text
                .get(after + us..after + us + 4)
                .filter(|_| run % 2 == 1 && us > 0)
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .and_then(char::from_u32);
            made.is_some_and(|made| {
                DELIMITERS.contains(&made) || (made.is_alphanumeric() || made == '_' || made == '$') && !quoted(after - 1)
            })
        })
}
