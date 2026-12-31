//! The requests and notifications that a session sends, and the messages that answer them. Each
//! frame is written within the budget of its request. A frame that cannot be written in time,
//! a request that has no answer in its bound, and a server that is gone close the session: the
//! server may hold a partial frame, so it is settled before the caller is answered.
//!
//! Each module owns one part of the exchange: `request` asks and reads the answer, `pipeline` asks
//! many at once, `notify` sends without an answer, `wait` reads until a notification, `serve`
//! answers the server's own requests, `frames` moves one frame, and `lifecycle` ends the session.

mod frames;
mod lifecycle;
mod notify;
mod pipeline;
mod request;
mod serve;
mod wait;

pub(crate) use serve::file_uri_path;

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
