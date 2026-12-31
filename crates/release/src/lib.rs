//! Installs the pinned programs of `ait_core::program` into an `ait_process::program::Store`,
//! and reads upstream documents over bounded HTTPS.

mod http;
mod install;
mod package;

pub use http::{Document, Fetch, Https};
pub use install::install;
pub use package::{BASEDPYRIGHT, Package, install_package};
