//! Where the identifier at a place is declared: the definitions that the language provider of its
//! file gives for it. The place is refused by name when no provider reads its file, or when it
//! holds no identifier of code. A provider that cannot start makes the question unavailable.

use std::path::Path;

use ait_core::Outcome;
use code_contract::{FindAnswer, FindOutcome, Gap, Position, Refusal, WorkspacePath};

use crate::Code;
use crate::provider::{BASEDPYRIGHT, Profile, SVELTE};
use crate::provider::{LOAD_BOUND, Language, PLACE_PROVIDERS};
use crate::workspace;

use super::{Ending, leaves_it_fit};

/// A place answer examines one place, so its coverage counts one.
const PLACES_EXAMINED: u32 = 1;

#[derive(Clone, Copy)]
enum PlaceProvider {
    Leased(Language),
    OneCall(&'static Profile),
}

impl Code {
    /// The definitions of the identifier at `at` in `file`, from the provider of the file's language.
    pub(super) fn find_at_place(
        &self,
        file: &WorkspacePath,
        at: Position,
        stop: &dyn Fn() -> bool,
    ) -> Result<FindOutcome, Ending> {
        let path = Path::new(file.as_str());
        if path.extension().and_then(|extension| extension.to_str()) == Some("vue") {
            return self.find_at_vue(file, at, stop);
        }
        if crate::syntax::language::of(path) == Some(code_contract::LanguageName::Python) {
            return self.find_at_with(PlaceProvider::OneCall(&BASEDPYRIGHT), file, at, stop);
        }
        if crate::syntax::svelte_script::is_svelte(file) {
            return self.find_at_with(PlaceProvider::OneCall(&SVELTE), file, at, stop);
        }
        let language = Language::of(path)
            .filter(|language| PLACE_PROVIDERS.contains(language))
            .ok_or_else(|| Refusal::NoProviderForFile { file: file.clone() })?;
        self.find_at_with(PlaceProvider::Leased(language), file, at, stop)
    }

    pub(crate) fn definition_source(&self, file: &WorkspacePath, stop: &dyn Fn() -> bool) -> Result<String, Ending> {
        Ending::check_stop(stop)?;
        workspace::target_text(&self.workspace, file).map_err(Ending::from)
    }

    fn find_at_with(
        &self,
        place: PlaceProvider,
        file: &WorkspacePath,
        at: Position,
        stop: &dyn Fn() -> bool,
    ) -> Result<FindOutcome, Ending> {
        let text = self.definition_source(file, stop)?;
        let occurrence = workspace::require_identifier(file, at, workspace::code_identifier_at(&text, file, at))?;
        let mut provider = match place {
            PlaceProvider::Leased(language) => self.lease(language, LOAD_BOUND, stop)?,
            PlaceProvider::OneCall(profile) => self.lease_profile(profile, LOAD_BOUND, stop)?,
        };
        if let Some(reason) = provider.not_ready().map(str::to_owned) {
            provider.give_back(false);
            let gap = Gap::ProviderNotReady { file: file.clone(), at: vec![at], reason };
            return Ok(Outcome::settle(
                FindAnswer::Place { definitions: Vec::new() },
                PLACES_EXAMINED,
                vec![gap],
            ));
        }
        let asked = provider.definitions_at(file, &text, &occurrence, stop);
        provider.give_back(matches!(place, PlaceProvider::Leased(_)) && leaves_it_fit(&asked));
        let (definitions, gaps) = asked?;
        Ok(Outcome::settle(
            FindAnswer::Place { definitions },
            PLACES_EXAMINED,
            gaps,
        ))
    }
}

#[cfg(test)]
#[path = "../../tests/process/internal/find_at_python.rs"]
mod process;

#[cfg(test)]
#[path = "../../tests/process/internal/find_at_json_yaml.rs"]
mod json_yaml_process;
