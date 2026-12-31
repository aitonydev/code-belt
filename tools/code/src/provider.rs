//! What the language server is asked, and what its answers mean.
//!
//! Three steps give the places that refer to the target. Open every candidate file. Ask for
//! the references with the declarations included. Ask once more at each binding that takes the
//! target out of an object, when the first answer lists the property of that binding. Then
//! every occurrence that the list does not hold is asked for its definition. The result is a
//! record of what the server said about each occurrence; `answer` decides what it means.
//!
//! No type of the protocol leaves this module, and no place is compared as the text of a URI:
//! a place is a file of the workspace, a line and a UTF-16 unit.

mod actions;
mod anew;
pub(crate) mod angular;
pub(crate) mod basedpyright;
mod by_scope;
mod capability;
mod cargo_folder;
mod client;
pub(crate) mod components;
mod definitions;
mod diagnostics;
mod disk;
mod expansions;
mod failure;
mod forwarding;
mod generated;
pub(crate) mod governed;
mod handlers;
mod heirs;
mod hierarchy;
mod implementations;
mod imports;
mod indent;
mod javascript_bundle;
pub(crate) mod json;
mod listing;
mod lockfile;
mod module_references;
mod navigation;
mod omitted;
mod open_types;
pub(crate) mod orm;
mod other_members;
mod outline;
mod place;
mod population;
mod prefetch;
mod profile;
mod question;
mod rename;
mod rename_exports;
mod rename_implementations;
mod runnables;
mod runtime;
pub(crate) mod rust_project;
mod schema;
pub(crate) mod svelte;
pub(crate) mod tailwind;
mod text;
mod uri;
mod uses;
mod view;
pub(crate) mod vue;
mod witness;
pub(crate) mod yaml;

use crate::session::NotStarted;

/// Whether the pinned Angular language server is selected.
pub(crate) fn angular_is_selected() -> bool {
    javascript_bundle::is_selected(&angular::PIN)
}

/// Whether the pinned Angular language server is selected, and what it lacks.
pub(crate) fn angular_selection() -> BundleSelection {
    javascript_bundle::inspect(&angular::PIN, angular::RELEASE)
}

/// The release of the pinned JSON language server, when its bundle is there.
pub(crate) fn look_for_json() -> Result<String, NotStarted> {
    javascript_bundle::look(&json::PIN, json::RELEASE)
}

/// The release of the pinned YAML language server, when its bundle is there.
pub(crate) fn look_for_yaml() -> Result<String, NotStarted> {
    javascript_bundle::look(&yaml::PIN, yaml::RELEASE)
}

pub(crate) use actions::range_of;
pub(crate) use cargo_folder::cargo_folder;
pub(crate) use client::{Analysed, Provider};
pub(crate) use failure::{Failure, failed};
pub(crate) use hierarchy::{HierarchyFailure, TypeHierarchyFacts, TypeItem, TypeKind};
pub(crate) use javascript_bundle::{BundleAvailability, BundleSelection};
pub(crate) use lockfile::{LOCK_PATH, workspace_lock};
pub(crate) use omitted::Leaving;
pub(crate) use other_members::OtherMembers;
pub(crate) use place::definition_file;
pub(crate) use population::{Named, Population};
pub(crate) use prefetch::{AHEAD, Ahead};
pub(crate) use profile::Profile;
#[cfg(test)]
pub(crate) use profile::TY;
pub(crate) use profile::{ANGULAR, BASEDPYRIGHT, JSON, RUFF, RUST_ANALYZER, SVELTE, TSRS, YAML};
pub(crate) use profile::{LANGUAGES, LOAD_BOUND, Language, PLACE_PROVIDERS};
pub(crate) use question::{Evidence, Projection, Question, Record};
pub(crate) use rename::{Renamed, Replacement, cannot_rename};
pub(crate) use runnables::{RunnableEvidence, toolchain_runnables};
pub(crate) use uses::Question as UsesQuestion;

#[cfg(test)]
use listing::Listed;

/// The process tier of the Rust provider: it starts the real rust-analyzer.
#[cfg(test)]
#[path = "../tests/process/internal/rust.rs"]
mod process;

#[cfg(test)]
#[path = "../tests/acceptance/internal/uses_floor.rs"]
mod acceptance;
