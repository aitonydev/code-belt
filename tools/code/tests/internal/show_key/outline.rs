//! The outline that `show` gives for each file of the key's section `outline`.

use code_contract::{ShowAnswer, SymbolName};
use serde_json::Value;

use super::{key, request, text_of};
use crate::show_text;

/// One line of an outline: the name, the line of the name, whether it is an import, and the
/// names of the members.
type Line = (String, u32, bool, Vec<String>);

/// The top-level declarations and the imports of an answer, in the order of their lines.
fn outlined(outline: &code_contract::FileOutline) -> Vec<Line> {
    let last = |name: &SymbolName| name.parts().last().cloned().unwrap_or_default();
    let mut got: Vec<Line> = outline
        .declarations
        .iter()
        .map(|it| {
            let members = it.members.iter().map(|member| last(&member.name)).collect();
            (
                last(&it.name),
                it.declaration.span.start().line.get(),
                false,
                members,
            )
        })
        .chain(outline.imports.iter().map(|import| {
            (
                import.local.clone(),
                import.span.start().line.get(),
                true,
                Vec::new(),
            )
        }))
        .collect();
    got.sort_by_key(|(_, line, _, _)| *line);
    got
}

/// The lines that the key states. Where the key lists no members, the test takes those found.
fn keyed(expected: &Value, got: &[Line]) -> Vec<Line> {
    expected
        .as_array()
        .expect("a list")
        .iter()
        .zip(got)
        .map(|(item, (_, _, _, members))| {
            let children = item["children"].as_array().map_or_else(
                || members.clone(),
                |children| {
                    children
                        .iter()
                        .map(|child| child.as_str().expect("a name").to_owned())
                        .collect()
                },
            );
            (
                item["name"].as_str().expect("a name").to_owned(),
                u32::try_from(item["line"].as_u64().expect("a line")).expect("a line"),
                item["import"].as_bool().unwrap_or(false),
                children,
            )
        })
        .collect()
}

/// `outline`: each top-level declaration and each import of the file, in the order of the line
/// of its name, with the names of the members where the key lists them.
#[test]
fn show_gives_the_outline_of_each_file_that_the_key_outlines() {
    let key = key();
    let files = key["outline"].as_object().expect("the section outline");
    let mut checked = 0;
    for (file, expected) in files.iter().filter(|(file, _)| *file != "about") {
        let answer = show_text(&request(file, None, None), text_of(file));
        let Ok(ShowAnswer::File { outline, .. }) = answer else {
            panic!("{file}: no outline: {answer:?}");
        };
        let got = outlined(&outline);
        let wanted = keyed(expected, &got);
        assert_eq!(
            got.len(),
            expected.as_array().map_or(0, Vec::len),
            "{file}: {got:?}"
        );
        assert_eq!(got, wanted, "{file}");
        checked += 1;
    }
    assert_eq!(checked, 3, "the section outline holds three files");
}
