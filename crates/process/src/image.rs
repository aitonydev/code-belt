//! Kernel identity of a running executable, independent of its pathname after replacement.

use std::{fmt, io};

/// One executable file instance. Equal instances identify the same kernel-backed image file,
/// not merely the same path or a compatible public contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutableInstance {
    device: u64,
    inode: u64,
}

impl fmt::Display for ExecutableInstance {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{:x}-{:x}", self.device, self.inode)
    }
}

/// Reads the kernel-backed executable identity of a live process.
///
/// # Errors
///
/// The process image is absent or unreadable, or this platform has no qualified image observer.
#[cfg(target_os = "linux")]
pub fn executable_instance(pid: u32) -> io::Result<ExecutableInstance> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(format!("/proc/{pid}/exe"))?;
    Ok(ExecutableInstance { device: metadata.dev(), inode: metadata.ino() })
}

/// The identity of this process's own executable, read once from its path. This platform reports
/// no image of another process, so that is never answered from a path.
///
/// # Errors
///
/// `Unsupported` for another process; the executable's path cannot be read for this one.
#[cfg(not(target_os = "linux"))]
pub fn executable_instance(pid: u32) -> io::Result<ExecutableInstance> {
    use std::os::unix::fs::MetadataExt;
    use std::sync::OnceLock;

    static OWN: OnceLock<ExecutableInstance> = OnceLock::new();
    if pid != std::process::id() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "executable_instance_unavailable: this platform reports no image of another process",
        ));
    }
    if let Some(own) = OWN.get() {
        return Ok(*own);
    }
    let metadata = std::fs::metadata(std::env::current_exe()?)?;
    Ok(*OWN.get_or_init(|| ExecutableInstance { device: metadata.dev(), inode: metadata.ino() }))
}
