use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the caller asked the operation to stop.
///
/// A tool looks at it between steps of long work, and ends with `Outcome::Cancelled` when it is
/// set. The frame never stops a tool by force, so the tool can settle what it started.
#[derive(Clone, Debug, Default)]
pub struct Cancellation(pub(crate) Arc<AtomicBool>);

impl Cancellation {
    /// True after a signal to stop, or after [`Cancellation::cancel`].
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Asks the operation to stop.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Lets the operation go on: a server clears the cancellation of a call that has ended, so
    /// that the next call starts uncancelled.
    pub fn clear(&self) {
        self.0.store(false, Ordering::Relaxed);
    }

    /// Sets this cancellation on a signal to interrupt or to terminate the process. When a signal
    /// cannot be watched, the call still runs; it then stops as the system stops it, which is
    /// what would happen without this frame.
    pub fn watch_signals(&self) {
        for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
            let _ = signal_hook::flag::register(signal, Arc::clone(&self.0));
        }
    }
}
