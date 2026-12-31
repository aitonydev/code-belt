//! A symbol that a macro call declares. The syntax of the file shows no declaration of it, so the
//! places that the provider defines as their own definition are its declarations.

use std::num::NonZeroU32;

use code_contract::{Gap, Position, Refusal, SymbolName, WorkspacePath};

use crate::provider::Provider;
use crate::workspace::Occurrence;

use super::selection::{not_found, spans};
use super::{Ending, Selection, answer_failed};

impl Selection<'_> {
    /// Declares a target that the syntax showed no declaration of. The answer keeps a gap: what
    /// else the macro makes of the name shows in no reference.
    pub(super) fn declare_unseen(
        &mut self,
        (file, name, line): (&WorkspacePath, &SymbolName, Option<NonZeroU32>),
        provider: &mut Provider,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), Ending> {
        if !self.declarations.is_empty() {
            return Ok(());
        }
        if let Some(reason) = provider.not_ready() {
            let detail = reason.to_owned();
            return Err(Ending::start_failed(detail));
        }
        self.declarations = self.self_defined(file, line, provider, stop)?;
        match self.declarations.as_slice() {
            [] => Err(not_found(file, name).into()),
            [declared] => {
                let at = vec![declared.position];
                self.gaps.push(made_by_a_macro(file, name, at));
                Ok(())
            }
            several => Err(Refusal::TargetAmbiguous { declarations: spans(file, several)? }.into()),
        }
    }

    fn self_defined(
        &self,
        file: &WorkspacePath,
        line: Option<NonZeroU32>,
        provider: &mut Provider,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Occurrence>, Ending> {
        let Some(target) = self.candidates.get(file) else {
            return Ok(Vec::new());
        };
        let mut places = target.occurrences.clone();
        Occurrence::rust_tokens(&mut places, &target.text).map_err(answer_failed)?;
        places.retain(|place| place.is_code && line.is_none_or(|line| place.position.line == line));
        let mut defined = Vec::new();
        for place in places {
            if provider.defines_itself(file, &place, stop)? {
                defined.push(place);
            }
        }
        Ok(defined)
    }
}

fn made_by_a_macro(file: &WorkspacePath, name: &SymbolName, at: Vec<Position>) -> Gap {
    let name = name.parts().join(".");
    crate::answer::no_verdict(
        file.clone(),
        at,
        format!(
            "no syntax declares `{name}` here: a macro makes it from this place, and may use it in ways that no reference shows"
        ),
    )
}
