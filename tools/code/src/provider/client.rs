//! One language server for a workspace: its start, the files that it was given, and the requests
//! that address a place in a file.

mod options;
mod startup;
mod state;

pub(crate) use options::Analysed;
pub(crate) use state::Provider;
