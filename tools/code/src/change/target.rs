//! The files that a change may write. Each is opened through its folder by descriptor, and no
//! link on its path is followed. The writer exchanges the staging file with the target, retaining
//! the displaced file until it has checked the bytes.

/// The longest file that a change reads or writes.
pub(crate) const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Why a file cannot be a target of a change.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum TargetFault {
    /// The file is not one that a change can write, and the reason in words.
    Unsafe(String),
    /// The platform cannot give a no-follow write that replaces a file in one step.
    #[cfg_attr(
        unix,
        allow(
            dead_code,
            reason = "only a platform without descriptor writes constructs it"
        )
    )]
    Unsupported(String),
}

/// Why the bytes of a target were not replaced.
#[derive(Debug, Eq, PartialEq)]
#[cfg_attr(
    not(unix),
    allow(
        dead_code,
        reason = "only a platform with descriptor writes constructs it"
    )
)]
pub(super) enum Replace {
    /// The target changed after the plan read it, so the bytes of the change were not written.
    Changed,
    /// The replacement failed, with the reason in words.
    Failed(String),
    /// The platform or file system does not support atomic exchange.
    Unsupported(String),
    /// The exchange wrote the new bytes but could not settle the staging name.
    Published(String),
}

impl Replace {
    pub(super) fn reason(self, changed: &str) -> String {
        match self {
            Self::Changed => changed.to_owned(),
            Self::Failed(reason) | Self::Unsupported(reason) | Self::Published(reason) => reason,
        }
    }
}

impl TargetFault {
    pub(super) fn reason(self) -> String {
        match self {
            Self::Unsafe(reason) | Self::Unsupported(reason) => reason,
        }
    }
}

// The platform files sit beside this one: a folder named `target` is ignored by the repository's
// `.gitignore`, which keeps the build output of Cargo.
#[cfg(unix)]
#[path = "target_unix.rs"]
mod unix;
#[cfg(unix)]
pub(super) use unix::{Root, Target};

#[cfg(not(unix))]
#[path = "target_refusing.rs"]
mod refusing;
#[cfg(not(unix))]
pub(super) use refusing::{Root, Target};
