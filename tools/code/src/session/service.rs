//! The service of kept servers: one process for the machine that holds language servers and answers
//! every caller that asks with the lifetime `kept`. Its name in the
//! command line and its environment variables is the keeper (`code-belt keep`, `CODE_BELT_KEEPER_*`).
//!
//! A caller sends one question on a Unix socket in the service's folder and reads one outcome.
//! When no service listens, the caller starts one (`code-belt keep`) in a memory-bounded user scope
//! under `app.slice`, outside the caller's control group. The service owns every server it
//! starts:
//!
//! - it holds at most `CODE_BELT_KEEPER_CAP` servers (16 by default) and as many as its memory takes, and the
//!   server that was used longest ago ends first;
//! - it has at most `CODE_BELT_KEEPER_INFLIGHT` questions in flight (32 by default); a question past that
//!   limit is turned away at once, and its caller asks again for a while;
//! - a server that no question used for `CODE_BELT_KEEPER_IDLE_SECONDS` (600 by default) ends, and the
//!   service ends when it holds none, has no question in flight, and has been idle as long;
//! - when it is told to stop (SIGINT or SIGTERM), it accepts no more questions, asks the questions
//!   in flight to stop, gives them a bound of two seconds to end, and then stops every server.
//!   An unverified provider cleanup fails the keeper and retains its runtime markers;
//! - each server reads its requests from a pipe that only the service holds, and it ends when that
//!   pipe closes, so a kill of the service ends its servers too.
//!
//! An explicit `CODE_BELT_KEEPER_DIR` is exact and rejects a different keeper executable. Defaults
//! use the runtime or temporary directory with a running-image namespace. Older generations
//! retain their owners and expire independently. The folder is readable by its owner only.

mod client;
mod control;
mod limits;
mod place;
mod server;
mod wire;

pub(crate) use client::{outcome_of_the_keeper, session_status, session_stop};
pub use server::keep;
pub(crate) use wire::Question;
