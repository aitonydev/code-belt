//! Framework declarations in the root package and in admitted workspace packages.

mod discovery;
mod manifest;

#[cfg(test)]
#[path = "packages/entry_point_tests.rs"]
mod entry_point_tests;

pub(in crate::conventions) use discovery::{Enabled, declared, declares_nothing, package_names};
#[cfg(test)]
pub(in crate::conventions) use manifest::detected;
pub(in crate::conventions) use manifest::{declares, entry_points};
