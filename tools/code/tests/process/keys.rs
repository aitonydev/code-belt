//! The acceptance of `refs` and of `can-delete`.
//!
//! Every test runs the built executable with the language server that the repository pins, in
//! a temporary folder of its own. The two fixtures are compared with their keys, which were
//! made by hand and never by a tool. Each small case holds one thing that the first build of
//! this slice answered wrongly, with the positions counted by hand.

use std::collections::{BTreeMap, BTreeSet};
#[cfg(target_os = "linux")]
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::asking::{
    assert_pinned_tsrs, code, keyed, list, others, others_with, path_with_tsrs, place, references, text, workspace_root,
};

#[path = "keys/answer_key.rs"]
mod answer_key;
#[path = "keys/approved.rs"]
mod approved;
#[path = "keys/approved_rows.rs"]
mod approved_rows;
#[path = "keys/bindings.rs"]
mod bindings;
#[path = "keys/chain.rs"]
mod chain;
#[path = "keys/chain_drawn.rs"]
mod chain_drawn;
#[path = "keys/chain_read.rs"]
mod chain_read;
#[path = "keys/chain_siblings.rs"]
mod chain_siblings;
#[cfg(target_os = "linux")]
mod declared;
#[path = "keys/gaps.rs"]
mod gaps;
#[path = "keys/gaps_unix.rs"]
mod gaps_unix;
#[path = "keys/handlers.rs"]
mod handlers;
#[path = "keys/key.rs"]
mod key;
#[cfg(target_os = "linux")]
#[path = "keys/lifecycle.rs"]
mod lifecycle;
#[path = "keys/lines.rs"]
mod lines;
#[path = "keys/running.rs"]
mod running;
#[path = "keys/support.rs"]
mod support;
#[path = "keys/text.rs"]
mod text;
#[path = "keys/unresolved_import.rs"]
mod unresolved_import;

use answer_key::*;
use approved_rows::*;
#[cfg(target_os = "linux")]
use gaps_unix::*;
#[cfg(target_os = "linux")]
use lifecycle::*;
#[cfg(target_os = "linux")]
use running::*;
use support::*;
pub(crate) use support::{key_names, make_fixture, workspace, workspace_names};

/// One call of the executable with `--json`: its exit status and its reply.
pub(crate) fn ask_json(root: &Path, arguments: &[&str]) -> (Option<i32>, Value) {
    let mut all = arguments.to_vec();
    all.push("--json");
    let output = code(root, &all);
    let value = serde_json::from_slice(&output.stdout).expect("the reply is JSON");
    (output.status.code(), value)
}
