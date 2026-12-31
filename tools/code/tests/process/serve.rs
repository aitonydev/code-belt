//! `code-belt serve` and the kept sessions of its command line, tested with the built executable and
//! the pinned language server. The tests are split by what they prove: each file's header says which.

#[path = "serve/answers.rs"]
mod answers;
#[path = "serve/closing.rs"]
mod closing;
#[cfg(target_os = "linux")]
#[path = "serve/default_lifetime.rs"]
mod default_lifetime;
#[cfg(target_os = "linux")]
#[path = "serve/drain_in_flight.rs"]
mod drain_in_flight;
#[cfg(target_os = "linux")]
#[path = "serve/keeper.rs"]
mod keeper;
#[cfg(target_os = "linux")]
#[path = "serve/keeper_cgroup.rs"]
mod keeper_cgroup;
#[cfg(target_os = "linux")]
#[path = "serve/kept.rs"]
mod kept;
#[cfg(target_os = "linux")]
#[path = "serve/kept_find.rs"]
mod kept_find;
#[cfg(target_os = "linux")]
#[path = "serve/kept_unused.rs"]
mod kept_unused;
#[cfg(target_os = "linux")]
#[path = "serve/kept_uses.rs"]
mod kept_uses;
#[path = "serve/listing.rs"]
mod listing;
#[cfg(target_os = "linux")]
#[path = "serve/long_line.rs"]
mod long_line;
#[cfg(target_os = "linux")]
#[path = "serve/service.rs"]
mod service;
#[cfg(target_os = "linux")]
#[path = "serve/silent_server.rs"]
mod silent_server;
#[path = "serve/start_errors.rs"]
mod start_errors;
#[cfg(target_os = "linux")]
#[path = "serve/status_while_asking.rs"]
mod status_while_asking;
#[cfg(target_os = "linux")]
#[path = "serve/stop_unsettled.rs"]
mod stop_unsettled;
#[path = "serve/support.rs"]
pub(crate) mod support;
