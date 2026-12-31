//! The test kit of every surface of a tool: the comparison of an old answer with a new one, the
//! checks of a built executable against the declarations of its operations (the feature `cli`),
//! and the checks and writing of the generated contract files (the feature `contract`). The feature
//! `fs` gives a test the private folder that a store or a program needs for its ancestry.
//!
//! A new tool is accepted against the tool it replaces. The two answers to one question must be
//! equal, except where a difference is intended and has a reason. Each executable is held to its
//! declarations: `describe` holds its operation list, its version line names its commit, and
//! each declared ending is reached by a real call. Each contract crate's generated files are what
//! its Rust types make. This crate is a dev-dependency only; no tool behaviour depends on it.
//!
//! Each surface is one module behind its own feature, so a test pulls in only what it drives.

use std::fmt;

#[cfg(feature = "cli")]
mod cli;
mod clock;
#[cfg(feature = "contract")]
mod contract;
#[cfg(all(feature = "fs", unix))]
mod private;
#[cfg(feature = "contract")]
mod projection;
#[cfg(feature = "contract")]
pub use projection::check_projections;

pub use clock::ManualClock;

#[cfg(all(feature = "fs", unix))]
pub use private::private_folder;

#[cfg(feature = "cli")]
pub use cli::{Case, assert_describes, assert_endings_reached, assert_version_names_its_commit};
#[cfg(feature = "contract")]
pub use contract::{
    assert_committed, assert_operations, assert_types, generated_folder, read_schema, schema_shape, sdk_folder, write_generated,
};

use serde_json::Value;

/// A difference between the old answer and the new one that is meant, with its reason.
#[derive(Clone, Copy, Debug)]
pub struct Intended {
    /// Where the difference is: a JSON Pointer with escaped components. A part `*` stands for any
    /// one part. The path also covers everything below it. Example: `/references/*/usage`.
    pub at: &'static str,
    /// Why the new tool differs here.
    pub because: &'static str,
}

/// One fault that a comparison found.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Finding {
    /// The two answers differ here, and no intended difference covers it.
    Unintended {
        at: String,
        old: Option<Value>,
        new: Option<Value>,
    },
    /// An intended difference is listed, and the two answers do not differ there any more.
    NoLongerDiffers { at: String, because: String },
}

impl fmt::Display for Finding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let show = |value: &Option<Value>| {
            value
                .as_ref()
                .map_or_else(|| "absent".to_owned(), Value::to_string)
        };
        match self {
            Self::Unintended { at, old, new } => write!(
                formatter,
                "{at}: the old answer has {}, the new answer has {}",
                show(old),
                show(new)
            ),
            Self::NoLongerDiffers { at, because } => write!(
                formatter,
                "{at}: listed as an intended difference ({because}), and the answers are equal there"
            ),
        }
    }
}

/// Compares an old answer with a new one.
///
/// It returns every difference that the list does not cover, and every listed difference that
/// does not occur. An empty result means that the answers agree as intended. A listed difference
/// that no longer occurs is a fault too: without that rule the list would keep excuses for
/// differences that were repaired, and would hide the next one at the same place.
pub fn compare(old: &Value, new: &Value, intended: &[Intended]) -> Vec<Finding> {
    let mut differences = Vec::new();
    differ(old, new, &mut Vec::new(), &mut differences);

    let mut used = vec![false; intended.len()];
    let mut findings = Vec::new();
    for (path, old, new) in differences {
        let covered = intended
            .iter()
            .zip(&mut used)
            .fold(false, |covered, (entry, used)| {
                let matches = covers(entry.at, &path);
                *used |= matches;
                covered | matches
            });
        if !covered {
            findings.push(Finding::Unintended { at: pointer(&path), old, new });
        }
    }
    findings.extend(
        intended
            .iter()
            .zip(used)
            .filter(|(_, used)| !used)
            .map(|(entry, _)| Finding::NoLongerDiffers { at: entry.at.to_owned(), because: entry.because.to_owned() }),
    );
    findings
}

type Difference = (Vec<String>, Option<Value>, Option<Value>);

fn differ(old: &Value, new: &Value, path: &mut Vec<String>, out: &mut Vec<Difference>) {
    match (old, new) {
        (Value::Object(old), Value::Object(new)) => {
            let mut keys: Vec<&String> = old.keys().chain(new.keys()).collect();
            keys.sort_unstable();
            keys.dedup();
            for key in keys {
                path.push(key.clone());
                side(old.get(key), new.get(key), path, out);
                path.pop();
            }
        }
        (Value::Array(old), Value::Array(new)) => {
            for index in 0..old.len().max(new.len()) {
                path.push(index.to_string());
                side(old.get(index), new.get(index), path, out);
                path.pop();
            }
        }
        _ if old == new => {}
        _ => out.push((path.clone(), Some(old.clone()), Some(new.clone()))),
    }
}

fn side(old: Option<&Value>, new: Option<&Value>, path: &mut Vec<String>, out: &mut Vec<Difference>) {
    match (old, new) {
        (Some(old), Some(new)) => differ(old, new, path, out),
        (None, None) => {}
        (old, new) => out.push((path.clone(), old.cloned(), new.cloned())),
    }
}

fn covers(pattern: &str, path: &[String]) -> bool {
    let parts: Vec<&str> = pattern.split('/').filter(|part| !part.is_empty()).collect();
    parts.len() <= path.len()
        && parts
            .iter()
            .zip(path)
            .all(|(part, at)| *part == "*" || *part == escape_pointer_segment(at))
}

fn pointer(path: &[String]) -> String {
    if path.is_empty() {
        "/".to_owned()
    } else {
        path.iter().fold(String::new(), |mut pointer, part| {
            pointer.push('/');
            pointer.push_str(&escape_pointer_segment(part));
            pointer
        })
    }
}

/// Escapes one JSON Pointer path component according to RFC 6901.
pub fn escape_pointer_segment(part: &str) -> String {
    part.replace('~', "~0").replace('/', "~1")
}
