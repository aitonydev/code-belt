//! Definition requests for the outgoing identifier population.
use super::navigation::Sources;
use super::{Failure, Language, Provider};
use crate::answer::uses::{Examined, Said};
use crate::session::NoAnswer;
use crate::workspace::Occurrence;
use code_contract::{UsedSymbol, WorkspacePath};
use std::collections::{BTreeMap, HashSet};

/// The types of the language itself. rust-analyzer gives no definition for them, and none is in
/// the workspace: where it gives none, a use of one is a use of something outside it.
const PRIMITIVES: [&str; 17] = [
    "bool", "char", "str", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64",
];

/// What it means that the provider gave no definition for a word: a type of the language itself
/// is outside the workspace, and any other name is one that nothing defines, a gap.
fn without_definition(spelling: &str) -> Said {
    if PRIMITIVES.contains(&spelling) {
        Said::Targets(vec![UsedSymbol::External {}])
    } else {
        Said::Failed("the provider gave no definition for this identifier".to_owned())
    }
}

/// Whether the name at `start` is the method of a Java method reference, `Owner::getName`.
fn is_method_reference(language: Option<Language>, text: &str, start: usize) -> bool {
    language == Some(Language::Java) && text[..start].trim_end().ends_with("::")
}

/// What the server said of the name. Asked at the start of a method reference's name, it defines the
/// interface method that the reference fills, and a name of one character cannot be asked inside, so
/// there a definition outside the workspace is not the named method.
fn admitted(language: Option<Language>, text: &str, at: &Occurrence, said: Said) -> Said {
    let outside =
        matches!(&said, Said::Targets(targets) if targets.iter().all(|target| matches!(target, UsedSymbol::External {})));
    if outside && !at.has_inside() && is_method_reference(language, text, at.start_byte) {
        return Said::Failed(
            "the Java server names the interface method that this method reference fills, not the method".to_owned(),
        );
    }
    said
}

pub(crate) struct Question<'q> {
    pub file: &'q WorkspacePath,
    pub text: &'q str,
    pub population: Vec<(Occurrence, bool)>,
    pub initial: &'q BTreeMap<WorkspacePath, blake3::Hash>,
    pub stop: &'q dyn Fn() -> bool,
}

impl Provider {
    pub(crate) fn uses_in(&mut self, question: Question<'_>) -> Result<Vec<Examined>, Failure> {
        let Question { file, text, population, initial, stop } = question;
        let language = Language::of(std::path::Path::new(file.as_str()));
        self.open(file, text, stop)?;
        let used: Vec<_> = population
            .iter()
            .filter_map(|(at, declares)| (!declares).then_some((file, at)))
            .collect();
        self.definitions_ahead(&used, stop)?;
        let mut sources = Sources::new(&self.root, initial);
        let mut examined = Vec::with_capacity(population.len());
        for (occurrence, declares) in population {
            if stop() {
                return Err(Failure::Cancelled);
            }
            let spelling = text[occurrence.start_byte..occurrence.end_byte].to_owned();
            let said = if declares {
                Said::NotReference
            } else {
                self.outgoing(file, &occurrence, &spelling, &mut sources, stop)?
            };
            let said = admitted(language, text, &occurrence, said);
            examined.push(Examined { occurrence, spelling, said });
        }
        Ok(examined)
    }

    fn outgoing(
        &mut self,
        file: &WorkspacePath,
        occurrence: &Occurrence,
        spelling: &str,
        sources: &mut Sources<'_>,
        stop: &dyn Fn() -> bool,
    ) -> Result<Said, Failure> {
        let definitions = match self.definitions(file, occurrence, stop) {
            Ok(definitions) => definitions,
            Err(NoAnswer::Stopped) => return Err(Failure::Cancelled),
            Err(NoAnswer::Failed(_, reason)) => return Ok(Said::Failed(reason)),
        };
        if definitions.is_empty() {
            return Ok(without_definition(spelling));
        }
        if definitions.iter().any(|(defined, range)| {
            defined.as_ref() == Some(file) && (range.start.line, range.start.character) == occurrence.place()
        }) {
            return Ok(Said::NotReference);
        }
        let targets = definitions
            .into_iter()
            .map(|(file, range)| {
                file.map_or(Ok(UsedSymbol::External {}), |file| {
                    sources.symbol(&file, range)
                })
            })
            .collect::<Result<Vec<_>, String>>();
        Ok(targets.map_or_else(Said::Failed, |mut targets| {
            let mut seen = HashSet::new();
            targets.retain(|target| seen.insert(target.clone()));
            Said::Targets(targets)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Language, is_method_reference};

    #[test]
    fn only_the_method_of_a_java_method_reference_is_one() {
        let at = |language, text: &str| is_method_reference(Some(language), text, text.find("label").expect("the name"));
        assert!(at(Language::Java, "map(Entity::label)"));
        assert!(!at(Language::Java, "entity.label()"));
        assert!(!at(Language::Rust, "Entity::label"));
    }
}
