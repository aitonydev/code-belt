use std::collections::{BTreeMap, BTreeSet};

use code_contract::{EvidenceSource, Limit, Origin, Provider};

use super::*;
use crate::answer::Entry;

const FILE: &str = "packages/core/src/unused.ts";

fn path(text: &str) -> WorkspacePath {
    WorkspacePath::parse(text).expect("a workspace path")
}

fn sources(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// A package that owns the file, with the key of its export map that reaches the file, when there is one.
fn package(private: bool, reach: Option<&str>) -> Owner {
    Owner::Package { name: "@fix/core".to_owned(), private, reach: reach.map(str::to_owned) }
}

fn decide(names: &[&str], owner: &Owner) -> Option<Keep> {
    keep(&path(FILE), &sources(names), owner)
}

#[test]
fn an_export_map_of_a_private_package_is_the_only_reason_and_the_native_verdict_stands() {
    assert_eq!(
        decide(&["package.json exports"], &package(true, Some("./*"))),
        Some(Keep::Private(Limit::RetainedByPackageExports {
            package: "@fix/core".to_owned(),
            export: "./*".to_owned(),
        }))
    );
}

#[test]
fn an_export_map_of_a_package_that_may_be_published_is_publishable_through_its_key() {
    assert_eq!(
        decide(&["package.json exports"], &package(false, Some("./*"))),
        Some(Keep::Publishable { package: "@fix/core".to_owned(), export: "./*".to_owned() })
    );
}

#[test]
fn a_default_entry_of_a_private_package_names_the_entry_file_and_the_native_verdict_stands() {
    // The packages/app case: `main` is kept only as the default entry.
    assert_eq!(
        decide(&["default index"], &package(true, None)),
        Some(Keep::Private(Limit::RetainedByEntry {
            file: FILE.to_owned(),
            source: "default index".to_owned(),
        }))
    );
}

#[test]
fn a_default_entry_of_a_package_that_may_be_published_is_publishable_through_its_root() {
    // `import "@fix/core"` from outside the workspace reaches the default index.
    assert_eq!(
        decide(&["default index"], &package(false, None)),
        Some(Keep::Publishable { package: "@fix/core".to_owned(), export: ".".to_owned() })
    );
}

#[test]
fn a_main_label_of_a_public_package_is_publishable_through_its_root() {
    assert_eq!(
        decide(&["package.json main"], &package(false, Some("./*"))),
        Some(Keep::Publishable { package: "@fix/core".to_owned(), export: ".".to_owned() })
    );
}

#[test]
fn a_module_label_of_a_private_package_is_kept_by_its_entry_and_names_the_module_field() {
    assert_eq!(
        decide(&["package.json module"], &package(true, None)),
        Some(Keep::Private(Limit::RetainedByEntry {
            file: FILE.to_owned(),
            source: "package.json module".to_owned(),
        }))
    );
}

#[test]
fn a_file_with_no_owning_package_is_kept_by_its_entry_and_nothing_can_publish_it() {
    assert_eq!(
        decide(&["default index"], &Owner::Standalone),
        Some(Keep::Private(Limit::RetainedByEntry {
            file: FILE.to_owned(),
            source: "default index".to_owned(),
        }))
    );
}

#[test]
fn another_source_beside_the_package_sources_is_a_disagreement() {
    assert_eq!(
        decide(
            &["package.json exports", "nextjs"],
            &package(true, Some("./*"))
        ),
        None
    );
    assert_eq!(
        decide(&["default index", "astro"], &package(false, None)),
        None
    );
}

#[test]
fn a_framework_plugin_that_keeps_the_file_is_a_disagreement_even_inside_a_private_package() {
    assert_eq!(decide(&["nextjs"], &package(true, Some("./*"))), None);
    assert_eq!(decide(&["astro"], &Owner::Standalone), None);
}

#[test]
fn an_export_source_that_no_export_key_reaches_is_a_disagreement() {
    assert_eq!(
        decide(&["package.json exports"], &package(true, None)),
        None
    );
    assert_eq!(decide(&["package.json exports"], &Owner::Standalone), None);
}

#[test]
fn a_file_that_fallow_keeps_from_no_source_is_a_disagreement() {
    assert_eq!(decide(&[], &package(true, Some("./*"))), None);
}

#[test]
fn an_owner_that_could_not_be_read_is_a_disagreement_and_names_no_limit() {
    let dead_code = DeadCode {
        files: BTreeSet::new(),
        exports: BTreeSet::new(),
        entries: BTreeMap::from([(
            path(FILE),
            Entry { sources: sources(&["default index"]), owner: None },
        )]),
        hidden: Vec::new(),
        origin: Origin {
            source: EvidenceSource::ConventionSource,
            program: Provider { name: "fallow".to_owned(), version: "3.40.0".to_owned() },
        },
    };
    assert_eq!(dead_code.keep_of(&path(FILE)), None);
}
