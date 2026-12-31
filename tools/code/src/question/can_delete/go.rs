//! What deleting a Go constant changes though nothing refers to it: the value of the next one.

use code_contract::{Gap, Position, WorkspacePath};

use crate::{Code, syntax, workspace};

impl Code {
    /// A gap for each declaration that the constant below it counts from.
    pub(super) fn renumbered(&self, value: &super::ImplicitUses<'_>, file: &WorkspacePath) -> Vec<Gap> {
        let name = value.name.parts().last().map_or("", String::as_str);
        let text = workspace::text(&self.workspace, file).unwrap_or_default();
        super::declared_in(value, file)
            .into_iter()
            .filter(|at| numbers_the_next(&text, *at, name))
            .map(|at| {
                crate::answer::no_verdict(
                    file.clone(),
                    vec![at],
                    "a constant below it takes its value from its place, so deleting this one changes that value".to_owned(),
                )
            })
            .collect()
    }
}

/// Whether the constant declared at a place gives the next one its value; yes when the text does
/// not say.
fn numbers_the_next(text: &str, at: Position, name: &str) -> bool {
    let line = usize::try_from(at.line.get()).unwrap_or(usize::MAX);
    let above: usize = text
        .split_inclusive('\n')
        .take(line.saturating_sub(1))
        .map(str::len)
        .sum();
    text.get(above..)
        .and_then(|rest| rest.find(name))
        .and_then(|named| syntax::go_numbers_the_next(text, above + named))
        .unwrap_or(true)
}
