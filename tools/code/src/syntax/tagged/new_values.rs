//! Go 1.26 lets `new` take a value, `new(int32(0))`, which tree-sitter-go 0.25.0 reads only as a
//! type, so it fails to parse the file.

/// What only a type starts with: the argument of such a `new` stays as the grammar reads it.
const TYPE_ONLY: [&str; 6] = ["[", "map[", "chan ", "func(", "struct{", "interface{"];

/// The text with each `new` that takes a value renamed to another name of the same length, so that
/// the call reads as any call and every byte keeps its place: names are read from the original text.
/// None when there is nothing to rename.
pub(super) fn renamed(text: &str) -> Option<String> {
    let mut renamed = text.to_owned();
    let calls = text.match_indices("new(").filter(|(at, call)| {
        let joined = |before: char| before.is_alphanumeric() || before == '_';
        let argument = text[at + call.len()..].trim_start();
        !text[..*at].ends_with(joined) && !TYPE_ONLY.iter().any(|start| argument.starts_with(start))
    });
    for (at, _) in calls {
        renamed.replace_range(at..at + "new".len(), "nxw");
    }
    (renamed != text).then_some(renamed)
}
