//! The release pins shared by tools and the identities their executables report.
use std::sync::OnceLock;

use serde::Deserialize;

use super::{ToolName, ToolPin};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Catalogue {
    schema: String,
    tools: Vec<ToolPin>,
    #[serde(default)]
    superseded: Vec<ToolPin>,
    reported_versions: Vec<ReportedVersion>,
}

/// A release whose executable prints a version other than its release name, such as a Bun canary.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportedVersion {
    name: ToolName,
    release: String,
    version: String,
}

#[expect(
    clippy::expect_used,
    reason = "the catalogue is an embedded, tested source file"
)]
fn catalogue() -> &'static Catalogue {
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    CATALOGUE.get_or_init(|| {
        let catalogue: Catalogue =
            serde_json::from_str(include_str!("tool-list.json")).expect("the embedded program catalogue is valid");
        assert_eq!(catalogue.schema, "ait.program-catalog/1");
        catalogue
    })
}

/// Returns the release pins built into this version of the shared store.
#[must_use]
pub fn pins() -> &'static [ToolPin] {
    &catalogue().tools
}

/// Returns the pins that a lock file may name: the listed pins, then the superseded pins that
/// this version still runs, so that each repository moves to a new pin with its own commit.
pub fn accepted_pins() -> impl Iterator<Item = &'static ToolPin> {
    catalogue().tools.iter().chain(&catalogue().superseded)
}

/// Matches the name and the release together: a superseded release of the same program keeps
/// its own reported version, so a mapping by name alone would give it the wrong one.
#[must_use]
pub fn expected_version(pin: &ToolPin) -> &str {
    catalogue()
        .reported_versions
        .iter()
        .find(|reported| reported.name == *pin.name() && reported.release == pin.version())
        .map_or_else(|| pin.version(), |reported| reported.version.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn accepted_bun(version: &str) -> &'static ToolPin {
        accepted_pins()
            .find(|pin| pin.name().as_str() == "bun-quality" && pin.version() == version)
            .unwrap()
    }

    #[test]
    fn the_catalogue_has_one_pin_per_name_and_each_reported_version_names_an_accepted_pin() {
        let names: BTreeSet<_> = pins().iter().map(ToolPin::name).collect();
        assert_eq!(names.len(), pins().len());
        for reported in &catalogue().reported_versions {
            assert!(accepted_pins().any(|pin| pin.name() == &reported.name && pin.version() == reported.release));
            assert_ne!(reported.version, "");
        }
    }

    #[test]
    fn each_superseded_pin_is_an_older_release_of_a_listed_program() {
        for old in &catalogue().superseded {
            let listed = pins().iter().find(|pin| pin.name() == old.name()).unwrap();
            assert_ne!(listed.version(), old.version());
        }
        assert_eq!(
            accepted_pins().count(),
            pins().len() + catalogue().superseded.len()
        );
    }

    #[test]
    fn each_bun_release_checks_the_version_its_own_archive_reports() {
        assert_eq!(expected_version(accepted_bun("1.5.0")), "1.5.0");
        assert_eq!(
            expected_version(accepted_bun("1.4.5-canary.20261204.1")),
            "1.4.6"
        );
        assert_eq!(
            expected_version(accepted_bun("1.4.3-canary.20261017.1")),
            "1.4.4"
        );

        let listed = accepted_bun("1.4.5-canary.20261204.1");
        let unmapped = ToolPin::new(
            listed.name().clone(),
            "1.4.5".to_owned(),
            listed.files().clone(),
        )
        .unwrap();
        assert_eq!(expected_version(&unmapped), "1.4.5");
    }
}
