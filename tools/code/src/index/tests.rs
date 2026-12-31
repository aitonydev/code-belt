//! The proofs of the index: an incremental refresh equals a rebuild, a deleted or renamed file takes
//! its semantic facts with it, a fact is labelled by the files it rests on, one workspace's index
//! is never read for another, a damaged database is rebuilt, and a second writer is refused.
#[path = "tests/fixtures.rs"]
mod fixtures;
#[path = "tests/generations.rs"]
mod generations;
#[path = "../../tests/process/internal/index_writers.rs"]
mod process;
#[path = "tests/refreshes.rs"]
mod refreshes;
#[path = "tests/writers.rs"]
mod writers;
