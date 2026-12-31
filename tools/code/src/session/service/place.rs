//! The folder of the service of this machine, and its two files: the socket that callers connect
//! to, and the file with the process id of the service. The folder is made for this user alone, and a
//! folder that another user owns, or that another user can write, is refused before anything binds in
//! it or connects to it.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use ait_core::Missing;
use rustix::process::geteuid;

/// The variables, beside the locations of the language-server bundles, that decide which server a
/// provider starts, where it finds it and its settings, and what that server builds.
const TOOLCHAIN_ENVIRONMENT: [&str; 20] = [
    "PATH",
    "HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "RUSTFLAGS",
    "CARGO_BUILD_TARGET",
    "GOPATH",
    "GOOS",
    "GOARCH",
    "TSRS_BINARY",
    "JAVA_HOME",
    "GEM_HOME",
    "GEM_PATH",
    "VIRTUAL_ENV",
    "RUSTUP_TOOLCHAIN",
    "GOROOT",
    "GOFLAGS",
];

/// Whether what a provider starts depends on the variable `name`: a toolchain choice, or the
/// location of a language-server bundle, which is named `CODE_<SERVER>_DIR`.
fn decides_a_provider(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        TOOLCHAIN_ENVIRONMENT.contains(&name)
            || (name.starts_with("CODE_") && name.ends_with("_DIR") && name != "CODE_BELT_KEEPER_DIR")
    })
}

/// A short name for the values that `environment` gives those variables. The keeper starts every
/// server from its own environment, so two callers may share a keeper only when these agree.
fn provider_environment(environment: impl Iterator<Item = (OsString, OsString)>) -> String {
    let chosen: BTreeMap<_, _> = environment
        .filter(|(name, _)| decides_a_provider(name))
        .collect();
    let mut digest = blake3::Hasher::new();
    for part in chosen.iter().flat_map(|(name, value)| [name, value]) {
        digest.update(part.as_encoded_bytes());
        digest.update(&[0]);
    }
    digest.finalize().to_hex()[..16].to_owned()
}

/// The default folder of the keeper that `image` runs for a caller with `environment`, under the
/// runtime folder `run` when the session has one.
fn default_folder(image: &str, run: Option<OsString>, environment: impl Iterator<Item = (OsString, OsString)>) -> PathBuf {
    let providers = provider_environment(environment);
    run.map_or_else(
        // A socket's path holds about 100 bytes, and macOS gives a long temporary folder.
        || {
            let name = blake3::hash(format!("{image}-{providers}").as_bytes()).to_hex();
            std::env::temp_dir().join(format!("code-{}", &name[..16]))
        },
        |run| PathBuf::from(run).join(format!("code-{image}-{providers}")),
    )
}

/// The folder of the service of this machine.
pub(super) struct Place {
    pub(super) folder: PathBuf,
}

impl Place {
    /// An explicit endpoint stays exact; defaults are namespaced by the running executable
    /// instance so an upgraded client cannot reuse an older implementation, and by the caller's
    /// provider environment so a kept session answers as a session of the call itself would.
    pub(super) fn of_this_machine() -> Result<Self, String> {
        if let Some(folder) = std::env::var_os("CODE_BELT_KEEPER_DIR") {
            return Ok(Self { folder: folder.into() });
        }
        let image = ait_process::executable_instance(std::process::id())
            .map_err(|error| format!("keeper executable identity: {error}"))?;
        let folder = default_folder(
            &image.to_string(),
            std::env::var_os("XDG_RUNTIME_DIR"),
            std::env::vars_os(),
        );
        Ok(Self { folder })
    }

    pub(super) fn socket(&self) -> PathBuf {
        self.folder.join("keeper.sock")
    }

    pub(super) fn pid(&self) -> PathBuf {
        self.folder.join("keeper.pid")
    }

    pub(super) fn publish_pid(&self) -> io::Result<()> {
        // The socket is already reachable. Callers can wait for a missing
        // record, but must refuse an empty or malformed one.
        let mut record = tempfile::NamedTempFile::new_in(&self.folder)?;
        write!(record, "{}", std::process::id())?;
        record.persist(self.pid())?;
        Ok(())
    }
}

/// The listening socket. `None`: another service answers on it already. A socket that nobody
/// answers on is left from a service that was killed, and is replaced.
pub(super) fn bind(place: &Place) -> Result<Option<UnixListener>, String> {
    let socket = place.socket();
    let failed = |error: io::Error| format!("{}: {error}", socket.display());
    match UnixListener::bind(&socket) {
        Ok(listener) => Ok(Some(listener)),
        Err(error) if error.kind() == ErrorKind::AddrInUse => {
            if UnixStream::connect(&socket).is_ok() {
                return Ok(None);
            }
            let _ = fs::remove_file(&socket);
            UnixListener::bind(&socket).map(Some).map_err(failed)
        }
        Err(error) => Err(failed(error)),
    }
}

/// Creates the folder of the service with mode 0700, when it is absent. Its parents are made as usual.
/// A folder that exists is left as it is, for `check_owned` to judge.
pub(super) fn make(folder: &Path) -> io::Result<()> {
    if let Some(parent) = folder.parent() {
        fs::create_dir_all(parent)?;
    }
    match DirBuilder::new().mode(0o700).create(folder) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        other => other,
    }
}

/// Checks the folder of the service before it is bound or connected: a folder of its own that `user`
/// owns and that no other user can write. A folder that does not exist is not checked, since no service
/// listens in it. The refusal names the folder.
fn check_owned(folder: &Path, user: u32) -> Result<(), Missing> {
    let refuse = |why: String| Missing {
        what: format!("the keeper's folder {} {why}", folder.display()),
        get_it_with: "remove that folder, or set CODE_BELT_KEEPER_DIR to a folder that only this user can write".to_owned(),
    };
    let meta = match folder.symlink_metadata() {
        Ok(meta) => meta,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(refuse(format!("cannot be read: {error}"))),
    };
    [
        (!meta.is_dir(), "is not a folder of its own"),
        (meta.uid() != user, "belongs to another user"),
        (meta.mode() & 0o022 != 0, "can be written by other users"),
    ]
    .into_iter()
    .find_map(|(fails, why)| fails.then_some(why))
    .map_or(Ok(()), |why| Err(refuse(why.to_owned())))
}

/// Checks this machine's folder as this user, before the service is bound or connected.
pub(super) fn check_here(place: &Place) -> Result<(), String> {
    check_owned(&place.folder, geteuid().as_raw()).map_err(|refusal| refusal.what)
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
