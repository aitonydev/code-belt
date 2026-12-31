//! The derived index of one workspace. It holds per-file facts keyed by the
//! digest of each file, and semantic facts keyed by declaration with the snapshot and the digests
//! they rest on. It answers inlined meaning and never a yes: `can-delete` does not read it.
//!
//! One writer takes an exclusive lock and writes committed generations; readers read what is
//! committed and label each semantic fact fresh, stale or pending. A damaged database, or one that
//! another workspace or schema owns, is deleted and rebuilt, because every row is derived.

mod facts;
mod fault;
mod location;
mod reader;
mod references;
mod rows;
mod schema;
mod store;
mod writer;

pub(crate) use crate::workspace::{Digests, capture};
pub(crate) use facts::{digest, outline_of};
pub(crate) use fault::IndexFault;
pub(crate) use location::{database_for, default_home};
pub(crate) use reader::{Reader, freshness};
pub(crate) use references::ReferenceSnapshot;
pub(crate) use writer::Writer;

pub(crate) fn origin() -> code_contract::Origin {
    code_contract::Origin {
        source: code_contract::EvidenceSource::Index,
        program: code_contract::Provider { name: "SQLite".to_owned(), version: rusqlite::version().to_owned() },
    }
}

#[cfg(test)]
pub(crate) use rows::{Basis, meaning_row};

#[cfg(test)]
#[path = "index/tests.rs"]
mod tests;
