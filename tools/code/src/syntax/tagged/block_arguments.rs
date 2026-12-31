//! tree-sitter-ruby 0.23.1 cannot read a call without parentheses whose last argument forwards the
//! anonymous block, `tag.div id: 1, &` (its issue 290), so a file that holds one has no tree. Such
//! an argument names nothing, so the text is read again with each one blanked: the comma and the
//! `&` become spaces, which keeps every other byte where it was. It retires when the grammar
//! release that holds its pull request 291 is pinned.

/// The text with every anonymous block argument that ends a line blanked, or none when it holds
/// none.
pub(super) fn blanked(text: &str) -> Option<String> {
    let sites: Vec<[usize; 2]> = text
        .match_indices('&')
        .filter_map(|(at, _)| argument_at(text, at))
        .collect();
    if sites.is_empty() {
        return None;
    }
    let mut bytes = text.as_bytes().to_vec();
    for blank in sites.into_iter().flatten() {
        if let Some(byte) = bytes.get_mut(blank) {
            *byte = b' ';
        }
    }
    String::from_utf8(bytes).ok()
}

/// The comma and the `&` of the anonymous block argument at `at`, when it is the last argument of
/// its line.
fn argument_at(text: &str, at: usize) -> Option<[usize; 2]> {
    let before = text.get(..at)?.trim_end_matches([' ', '\t']);
    let after = text.get(at + 1..)?.trim_start_matches([' ', '\t']);
    let ends_line = after.is_empty() || after.starts_with(['\n', '\r', '#']);
    (before.ends_with(',') && ends_line).then(|| [before.len() - 1, at])
}
