use super::basis::Provider;
use super::evidence::EvidenceSource;
use super::language::LanguageName;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Code Belt's evidence matrix for the current installation, as reported by `describe`.
#[derive(Clone, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DescribeAnswer {
    pub matrix: Vec<LanguageEvidence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<ProviderProfile>,
}

/// Optional component providers. Verified prerequisites do not establish workspace readiness or
/// complete framework coverage. The Angular profile answers for the templates of components when
/// a member of an Angular class is renamed. The component profile answers for Vue, Astro and MDX
/// files when a TypeScript declaration is renamed.
#[derive(Clone, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(tag = "profile", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProviderProfile {
    AngularTemplates { selection: ProviderSelection },
    SvelteScriptDefinitions { selection: ProviderSelection },
    VueScriptDefinitions { selection: ProviderSelection },
    ComponentRenames { selection: ProviderSelection },
}

/// An unset profile is unselected. A selected profile retains its available, missing or invalid
/// prerequisite outcome. Inspection starts no provider.
#[derive(Clone, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProviderSelection {
    Unselected {
        configuration: String,
        setup: String,
    },
    Selected {
        availability: EvidenceAvailability,
    },
}

/// The evidence sources available for a language or format.
#[derive(Clone, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LanguageEvidence {
    pub language: LanguageName,
    pub sources: Vec<SourceAvailability>,
}

/// The state of one evidence source in the matrix for one language or format.
#[derive(Clone, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceAvailability {
    pub source: EvidenceSource,
    pub status: EvidenceAvailability,
}

/// Whether and how one source can be used on this machine.
#[derive(Clone, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EvidenceAvailability {
    Available {
        program: Provider,
    },
    Missing {
        program: String,
        install: String,
    },
    Unavailable {
        program: String,
        reason: String,
        install: String,
    },
    Unsupported {},
}
