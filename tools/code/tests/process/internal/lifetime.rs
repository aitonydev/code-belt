//! The lifetime of a session, with real child processes. A fake server is a shell script that
//! stands for the language server, and it is started by the real spawn. Each test names the
//! failure that it guards, and each one checks the process table itself, not the reply.
#[path = "lifetime/fake.rs"]
mod fake;
#[path = "lifetime/frames.rs"]
mod frames;
#[path = "lifetime/shutdown.rs"]
mod shutdown;
