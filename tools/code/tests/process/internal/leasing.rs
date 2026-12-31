//! A question stopped before its language server starts starts none. Looking for the server is the
//! step before its spawn, so the proof looks at the answer of the lease with no server on the search
//! path: a stopped lease says cancelled, where a lease that is not stopped says the server is
//! unavailable. A check that ran after the look-up would say unavailable for both.
//!
//! The lease runs in a child of this test binary, so that its search path is its own. The parent
//! sets no variable of its own.
#[cfg(target_os = "linux")]
#[path = "leasing/admission.rs"]
mod admission;
#[path = "leasing/cold_load.rs"]
mod cold_load;
#[path = "leasing/interrupted.rs"]
mod interrupted;
#[path = "leasing/lease.rs"]
mod lease;
#[cfg(target_os = "linux")]
#[path = "leasing/pending_child.rs"]
mod pending_child;
#[cfg(target_os = "linux")]
#[path = "leasing/pending_owner.rs"]
mod pending_owner;
#[cfg(target_os = "linux")]
#[path = "leasing/shared.rs"]
mod shared;
#[path = "leasing/worktrees.rs"]
mod worktrees;
