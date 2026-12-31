//! Finds the metavariables of a pattern text: each `$NAME` whose name is a capture name.

/// Whether a text is a capture name: an upper-case letter, then upper-case letters, digits or `_`.
pub(super) fn is_metavariable(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|first| first.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// The metavariables of a text, each with the bytes of its `$` signs and name. An anonymous `$_`
/// names nothing and is not listed.
pub(super) fn metavariable_spans(text: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut found: Vec<(std::ops::Range<usize>, &str)> = Vec::new();
    let mut offset = 0;
    while let Some(at) = text[offset..].find('$') {
        let start = offset + at;
        let name_start = start + text[start..].len() - text[start..].trim_start_matches('$').len();
        let name = text[name_start..]
            .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
            .map_or(&text[name_start..], |end| {
                &text[name_start..name_start + end]
            });
        let end = name_start + name.len();
        if is_metavariable(name) {
            found.push((start..end, name));
        }
        offset = end.max(start + 1);
    }
    found
}

/// The distinct captures of a text, in order of first appearance.
pub(super) fn metavariables(text: &str) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for (_, name) in metavariable_spans(text) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}
