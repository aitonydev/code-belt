//! Code Belt's part of `describe`: which language servers each operation needs, and what this
//! machine lacks of them, with the command that installs each missing one.
//!
//! Program lookup belongs to the launch and store modules. The matrix assembles their results
//! with the evidence sources that are linked into the binary.

use std::collections::BTreeMap;

use ait_core::Missing;
use code_contract::{
    DescribeAnswer, EvidenceAvailability, EvidenceSource, LanguageEvidence, LanguageName, Origin, Provider, ProviderProfile,
    ProviderSelection, SourceAvailability,
};

use crate::provider::{
    BundleAvailability, Language, PLACE_PROVIDERS, RUFF, basedpyright, json, look_for_json, look_for_yaml, yaml,
};
use crate::session::{self, NotStarted};
use crate::syntax::formats::Format;

mod missing;

/// The version of a program that has not been asked for it.
pub(crate) const UNKNOWN_VERSION: &str = "unknown";

use missing::{CARGO, RUST_ANALYZER};
pub(crate) use missing::{TSC, TSRS, missing_program};

#[cfg(test)]
#[path = "describe/tests.rs"]
mod tests;

pub(crate) fn evidence_matrix() -> DescribeAnswer {
    use crate::provider::{angular, components, svelte, vue};
    DescribeAnswer {
        profiles: vec![
            ProviderProfile::AngularTemplates {
                selection: profile_selection(
                    angular::LANGUAGE_SERVER,
                    crate::provider::angular_selection(),
                ),
            },
            ProviderProfile::SvelteScriptDefinitions {
                selection: profile_selection(svelte::LANGUAGE_SERVER, svelte::inspect()),
            },
            ProviderProfile::VueScriptDefinitions { selection: profile_selection(vue::LANGUAGE_SERVER, vue::inspect()) },
            ProviderProfile::ComponentRenames {
                selection: profile_selection(components::LANGUAGE_SERVER, components::inspect()),
            },
        ],
        ..matrix(crate::conventions::availability())
    }
}

/// Whether the language server of one language can start.
pub(crate) fn language_server(language: Language) -> EvidenceAvailability {
    let profile = language.profile();
    let found = match language {
        Language::Python => basedpyright::look(),
        _ => look(profile.name),
    };
    provider_status(profile.name, found)
}

fn profile_selection(program: &str, inspected: crate::provider::BundleSelection) -> ProviderSelection {
    match inspected {
        crate::provider::BundleSelection::Unselected { configuration } => ProviderSelection::Unselected {
            configuration: configuration.to_owned(),
            setup: missing_program(program).get_it_with,
        },
        crate::provider::BundleSelection::Selected { availability } => {
            ProviderSelection::Selected { availability: profile_availability(program, availability) }
        }
    }
}

fn profile_availability(program: &str, availability: BundleAvailability) -> EvidenceAvailability {
    match availability {
        BundleAvailability::Available { version } => {
            EvidenceAvailability::Available { program: Provider { name: program.to_owned(), version } }
        }
        BundleAvailability::MissingBundle => provider_status(program, Err(NotStarted::Missing)),
        BundleAvailability::MissingNode => EvidenceAvailability::Missing {
            program: "the pinned Code Belt Node runtime".to_owned(),
            install: missing_program(program).get_it_with,
        },
        BundleAvailability::Invalid { reason } => provider_status(program, Err(NotStarted::Failed(reason))),
    }
}

fn matrix(fallow: EvidenceAvailability) -> DescribeAnswer {
    use EvidenceSource::LanguageProvider;

    let typescript = typescript_sources(fallow);
    let rust = rust_sources();
    let python = python_sources();
    let json = [(
        LanguageProvider,
        provider_status(json::LANGUAGE_SERVER, look_for_json()),
    )];
    let yaml = [(
        LanguageProvider,
        provider_status(yaml::LANGUAGE_SERVER, look_for_yaml()),
    )];
    let common = [
        linked(crate::pattern::origin()),
        linked(crate::index::origin()),
    ];
    DescribeAnswer {
        profiles: Vec::new(),
        matrix: LanguageName::ALL
            .into_iter()
            .map(|language| {
                let format =
                    Format::from_language(language).map(|format| [format.origin(), format.meaning_origin()].map(linked));
                let syntax = crate::syntax::syntax_only_origin(language).map(linked);
                let format_or_syntax = format.as_ref().map_or(syntax.as_slice(), |sources| sources);
                let specific: Vec<_> = match Language::for_name(language) {
                    Some(Language::TypeScript) => typescript.to_vec(),
                    Some(Language::Rust) => rust.to_vec(),
                    Some(Language::Python) => python.clone(),
                    Some(other) => format_or_syntax
                        .iter()
                        .cloned()
                        .chain([(
                            LanguageProvider,
                            provider_status(other.profile().name, look(other.profile().name)),
                        )])
                        .collect(),
                    None if language == LanguageName::Json => format_or_syntax.iter().chain(&json).cloned().collect(),
                    None if language == LanguageName::Yaml => format_or_syntax.iter().chain(&yaml).cloned().collect(),
                    None => format_or_syntax.to_vec(),
                };
                let links = crate::graph::by_name_origin(language).map(linked);
                let specific: Vec<_> = specific.into_iter().chain(links).collect();
                row(language, &specific, &common)
            })
            .collect(),
    }
}

fn typescript_sources(fallow: EvidenceAvailability) -> [(EvidenceSource, EvidenceAvailability); 4] {
    use EvidenceSource::{ConventionSource, LanguageProvider};

    [
        linked(crate::syntax::origin()),
        (LanguageProvider, provider_status(TSRS, look(TSRS))),
        linked(crate::graph::typescript_origin()),
        (ConventionSource, fallow),
    ]
}

fn rust_sources() -> [(EvidenceSource, EvidenceAvailability); 3] {
    use EvidenceSource::{LanguageProvider, ModuleGraph};

    [
        linked(crate::syntax::rust::origin()),
        (
            LanguageProvider,
            provider_status(RUST_ANALYZER, look(RUST_ANALYZER)),
        ),
        (ModuleGraph, provider_status(CARGO, look(CARGO))),
    ]
}

fn python_sources() -> Vec<(EvidenceSource, EvidenceAvailability)> {
    use EvidenceSource::LanguageProvider;

    [
        crate::syntax::syntax_only_origin(LanguageName::Python).map(linked),
        Some((
            LanguageProvider,
            provider_status(basedpyright::VERSION_PROGRAM, basedpyright::look()),
        )),
        Some((
            LanguageProvider,
            provider_status(RUFF.name, look(RUFF.name)),
        )),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn linked(origin: Origin) -> (EvidenceSource, EvidenceAvailability) {
    (
        origin.source,
        EvidenceAvailability::Available { program: origin.program },
    )
}

fn row(
    language: LanguageName,
    specific: &[(EvidenceSource, EvidenceAvailability)],
    common: &[(EvidenceSource, EvidenceAvailability)],
) -> LanguageEvidence {
    let sources = EvidenceSource::all()
        .map(|source| {
            let status = specific
                .iter()
                .chain(common)
                .find(|(offered, _)| *offered == source)
                .map_or(EvidenceAvailability::Unsupported {}, |(_, status)| {
                    status.clone()
                });
            SourceAvailability { source, status }
        })
        .collect();
    LanguageEvidence { language, sources }
}

/// Looks for a program on the search path. Its version stays unknown, because only the program can
/// name it and a description starts none.
fn look(program: &str) -> Result<String, NotStarted> {
    session::look(program).map(|()| UNKNOWN_VERSION.to_owned())
}

fn provider_status(program: &str, found: Result<String, NotStarted>) -> EvidenceAvailability {
    match found {
        Ok(version) => EvidenceAvailability::Available { program: Provider { name: program.to_owned(), version } },
        Err(NotStarted::Missing) => {
            EvidenceAvailability::Missing { program: program.to_owned(), install: missing_program(program).get_it_with }
        }
        Err(NotStarted::Failed(reason)) => EvidenceAvailability::Unavailable {
            program: program.to_owned(),
            reason,
            install: missing_program(program).get_it_with,
        },
    }
}

enum Prerequisites {
    Programs(&'static [&'static str]),
    FindAtPlace,
}

use Prerequisites::{FindAtPlace, Programs};

/// The programs that each operation can require, by operation key. A TypeScript check runs with
/// `tsrs`, and with the `tsc` of the project only where `tsrs` is missing.
const NEEDS: &[(&str, Prerequisites)] = &[
    ("refs", Programs(&[TSRS, RUST_ANALYZER])),
    ("can-delete-many", Programs(&[TSRS, RUST_ANALYZER])),
    ("find", FindAtPlace),
    (
        "show",
        Programs(&[RUST_ANALYZER, json::LANGUAGE_SERVER, yaml::LANGUAGE_SERVER]),
    ),
    ("unused", Programs(&[TSRS, RUST_ANALYZER])),
    ("change-rename", Programs(&[TSRS, RUST_ANALYZER, CARGO])),
    // Applying a move needs TypeScript resolution and the compiler that verifies the moved file.
    ("change-move", Programs(&[TSRS])),
    // Applying a rename plan requires the provider again, before compiler verification.
    ("change-apply", Programs(&[TSRS, RUST_ANALYZER, CARGO])),
    // A recovery writes back the bytes of a receipt and runs no check, so it needs nothing.
    ("change-recover", Programs(&[])),
    // A replacement that applies needs the compiler that verifies its language, as change-apply does.
    ("change-replace", Programs(&[TSRS, CARGO])),
    // A batch deletes on can-delete evidence and is verified by the compiler of each language.
    ("change-batch", Programs(&[TSRS, RUST_ANALYZER, CARGO])),
    // A rewrite that applies is verified by the compiler of its language, as a replacement is.
    ("change-rewrite", Programs(&[TSRS, CARGO])),
    ("change-rewrite-file", Programs(&[TSRS, CARGO])),
    ("change-list", Programs(&[TSRS, RUST_ANALYZER])),
    ("change-action", Programs(&[TSRS, RUST_ANALYZER, CARGO])),
    ("change-imports", Programs(&[TSRS, RUST_ANALYZER, CARGO])),
    // A deletion needs complete live can-delete evidence and the compiler that verifies its edit.
    ("change-delete", Programs(&[TSRS, RUST_ANALYZER, CARGO])),
    ("uses", Programs(&[TSRS, RUST_ANALYZER])),
    ("match", Programs(&[])), // Match reads the files with its own parsers, so it needs no server.
    ("probe", Programs(&[RUST_ANALYZER])),
    ("probe-runtime", Programs(&[])),
    ("reach", Programs(&[CARGO])),
    ("ask", Programs(&[])),
    ("session-status", Programs(&[])),
    ("session-stop", Programs(&[])),
    ("setup", Programs(&[])),
];

/// A single CLI description asks about each prerequisite once, including
/// missing programs. Live session launches still resolve their own programs.
pub(crate) fn inventory(mut installed: impl FnMut(&str) -> bool) -> BTreeMap<&'static str, Vec<Missing>> {
    let mut observations = BTreeMap::new();
    missing_servers(|name| *observations.entry(name).or_insert_with(|| installed(name)))
        .into_iter()
        .collect()
}

/// For each operation of Code Belt, by its key and in the order of the operation list, what this
/// machine lacks to run it: one `Missing` for each language server that `installed` says is not
/// there. An operation that needs nothing, or has everything, has an empty list.
fn missing_servers(mut installed: impl FnMut(&'static str) -> bool) -> Vec<(&'static str, Vec<Missing>)> {
    NEEDS
        .iter()
        .map(|(operation, _)| (*operation, lacking(operation, &mut installed)))
        .collect()
}

/// What one operation lacks when `installed` says what is there: every missing server.
fn lacking(operation: &str, mut installed: impl FnMut(&'static str) -> bool) -> Vec<Missing> {
    let requirement = NEEDS
        .iter()
        .find(|(key, _)| *key == operation)
        .map(|(_, requirement)| requirement);
    let (programs, place_providers) = match requirement {
        Some(Programs(programs)) => (*programs, &[][..]),
        Some(FindAtPlace) => (&[][..], PLACE_PROVIDERS),
        None => return Vec::new(),
    };
    programs
        .iter()
        .copied()
        .chain(
            place_providers
                .iter()
                .map(|language| language.profile().name),
        )
        .filter(|program| !installed(program))
        .map(|program| {
            let mut missing = missing_program(program);
            let language = match program {
                TSRS => "TypeScript",
                RUST_ANALYZER | CARGO => "Rust",
                json::LANGUAGE_SERVER => "JSON",
                yaml::LANGUAGE_SERVER => "YAML",
                _ => unreachable!("only known programs are prerequisites"),
            };
            missing.what = format!("{language} requires {}", missing.what);
            missing
        })
        .collect()
}
