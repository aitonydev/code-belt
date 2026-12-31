//! One question of Code Belt, from the target it names to its answer. Each child owns one decision
//! of that path. The crate root uses the names that this module re-exports.

mod actions;
mod angular;
mod apply;
mod batch;
mod can_delete;
mod chain;
mod components;
mod delete;
mod ending;
mod find;
mod find_at;
mod folder_move;
mod go_examples;
mod hierarchy;
mod judge;
mod layout;
mod leasing;
pub(crate) use leasing::{Lease, Servers};
mod macro_declared;
mod matching;
mod module_move;
mod nested;
mod package_names;
mod phases;
mod probe;
mod probe_crossings;
mod probe_dead_code;
mod probe_exports;
mod probe_generated;
mod probe_injection;
mod probe_population;
mod probe_test_reach;
mod python_imports;
mod recover;
mod refactors;
mod refs;
mod rename;
mod replace;
mod rewrite;
mod rewrite_file;
mod rewrite_settled;
mod selection;
mod show;
pub(crate) use show::Subject;
pub(crate) use show::meaning::pending as pending_meaning;
mod snapshot;
mod unused;
mod unused_files;

pub(crate) use ending::{Ending, answer_failed, leaves_it_fit, no_supported_sources, settled, settled_answer, steady};
#[cfg(test)]
pub(crate) use find::found_in;
pub(crate) use phases::Phases;
pub(crate) use probe::Judged;
pub(crate) use rename::rename_intent;
pub(crate) use selection::{Selection, declarations, not_found};
#[cfg(test)]
pub(crate) use show::show_text;
pub(crate) use snapshot::{combine, unchanged, verify_inputs};
