//! The population of one uses question: the identifiers that lie in the bodies of the selected
//! declarations, each with whether it declares the name it spells.
use crate::syntax::outline::Outline;
use crate::syntax::usage::Identifier;
use crate::workspace::{self, Occurrence};

pub(super) fn population(
    text: &str,
    outline: &Outline,
    selected: &[Occurrence],
    identifiers: Vec<Identifier>,
) -> Result<Vec<(Occurrence, bool)>, String> {
    let items = outline.walk();
    let bodies: Vec<_> = items
        .iter()
        .filter(|(_, item)| {
            selected
                .iter()
                .any(|declaration| declaration.start_byte == item.start)
        })
        .map(|(_, item)| item.node)
        .collect();
    if bodies.is_empty() {
        return Err("the selected declaration has no known source extent".to_owned());
    }
    identifiers
        .into_iter()
        .filter(|identifier| {
            bodies
                .iter()
                .any(|(start, end)| *start <= identifier.start && identifier.start < *end)
        })
        .map(|identifier| {
            Ok((
                workspace::occurrence_at(text, identifier.start, identifier.end)?,
                identifier.declares,
            ))
        })
        .collect()
}
