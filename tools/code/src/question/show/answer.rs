use crate::provider::{JSON, Profile, YAML};
use ait_core::Outcome;
use code_contract::{LanguageName, Refusal, ShowOutcome};

/// The outcome of a request that is refused.
pub(super) const fn refused(refusal: Refusal) -> ShowOutcome {
    Outcome::Refused { refusal }
}

pub(super) const fn schema_profile(language: LanguageName) -> Option<&'static Profile> {
    match language {
        LanguageName::Json => Some(&JSON),
        LanguageName::Yaml => Some(&YAML),
        _ => None,
    }
}
