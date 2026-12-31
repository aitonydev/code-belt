//! The keeper's prelaunch identity and native unit submission.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read, Write};
use std::num::NonZeroU64;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Child;

use ait_process::{ChildCommand, UserScope, spawn_detached};

use super::search_folders;

struct KeptUnit {
    folder: PathBuf,
    name: String,
    asked: Option<NonZeroU64>,
}

/// The least that the keeper may hold by default: what the servers of an ordinary workspace need.
const LEAST_CEILING: NonZeroU64 = NonZeroU64::new(6 * 1024 * 1024 * 1024).unwrap();

/// The most memory that the caller lets the keeper and its servers hold together, when it says so.
fn asked_ceiling() -> io::Result<Option<NonZeroU64>> {
    match std::env::var("CODE_BELT_KEEPER_MEMORY_BYTES") {
        Err(std::env::VarError::NotPresent) => Ok(None),
        set => set
            .ok()
            .and_then(|value| value.parse().ok())
            .map(Some)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "CODE_BELT_KEEPER_MEMORY_BYTES must be a positive integer in bytes",
                )
            }),
    }
}

impl KeptUnit {
    fn prepare(folder: &Path) -> io::Result<Self> {
        let asked = asked_ceiling()?;
        let folder = folder.canonicalize()?;
        let digest = blake3::hash(folder.as_os_str().as_encoded_bytes());
        let unit = Self { folder, name: format!("code-keeper-{digest}.scope"), asked };
        unit.record()?;
        Ok(unit)
    }

    /// The most that the keeper and its servers may hold together: what the caller asked for, or
    /// half of the memory of the machine. rust-analyzer alone holds 8 GB for the 240 crates of Zed.
    fn ceiling(&self) -> NonZeroU64 {
        self.asked.unwrap_or_else(|| {
            let half = super::memory::of_the_machine().and_then(|bytes| NonZeroU64::new(bytes / 2));
            half.map_or(LEAST_CEILING, |half| half.max(LEAST_CEILING))
        })
    }

    fn record(&self) -> io::Result<()> {
        use rustix::fs::{Mode, OFlags, open};
        let record = self.folder.join("keeper.unit");
        let descriptor = open(
            &record,
            OFlags::CREATE | OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::RUSR | Mode::WUSR,
        )?;
        let mut file = fs::File::from(descriptor);
        let budget = crate::session::Budget::after(std::time::Duration::from_secs(5));
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) if !budget.left().is_zero() => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(error) => return Err(error.into()),
            }
        }
        let meta = file.metadata()?;
        let private = [
            meta.is_file(),
            meta.nlink() == 1,
            meta.uid() == rustix::process::geteuid().as_raw(),
            meta.mode() & 0o022 == 0,
        ]
        .into_iter()
        .all(|valid| valid);
        if !private {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the keeper's unit record is not a private regular file",
            ));
        }
        let expected = format!("{}\n", self.name);
        if meta.len() == 0 {
            file.write_all(expected.as_bytes())?;
            return file.sync_all();
        }
        let mut observed = Vec::new();
        file.take(u64::try_from(expected.len()).unwrap_or(u64::MAX) + 1)
            .read_to_end(&mut observed)?;
        if observed != expected.as_bytes() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the keeper's owned-unit record disagrees with its folder",
            ));
        }
        Ok(())
    }

    /// `code-belt keep` for this folder, in the caller's environment. It runs in its own folder: the
    /// caller's may be deleted while the keeper lives, and no program starts in a deleted folder.
    /// So the names that are relative to the caller's folder are made absolute first. The caller's
    /// temporary folder may be deleted too, so the keeper has its own (`temporary`).
    fn command(&self, program: &Path) -> io::Result<ChildCommand> {
        let current = std::env::current_dir()?;
        let folder = current.join(&self.folder);
        let mut environment: BTreeMap<OsString, OsString> = std::env::vars_os().collect();
        environment.insert("CODE_BELT_KEEPER_DIR".into(), folder.as_os_str().to_owned());
        if let Some(temporary) = super::temporary::folder_of(&folder) {
            environment.insert("TMPDIR".into(), temporary.into_os_string());
        }
        if let Some(search_path) = environment.get_mut(OsStr::new("PATH")) {
            *search_path = std::env::join_paths(search_folders(search_path, Some(&current))).map_err(io::Error::other)?;
        }
        if let Some(binary) = environment
            .get_mut(OsStr::new("TSRS_BINARY"))
            .filter(|binary| !binary.is_empty())
        {
            *binary = current.join(&*binary).into_os_string();
        }
        Ok(ChildCommand { program: program.as_os_str().to_owned(), args: vec!["keep".into()], cwd: folder, environment })
    }

    fn launcher(&self, program: &Path) -> io::Result<UserScope> {
        UserScope::new(
            self.command(program)?,
            &self.name,
            "app.slice",
            self.ceiling(),
        )
    }

    /// Leaves the caller's session, so that its terminal cannot end the keeper, and records which
    /// executable holds itself under the ceiling. The keeper writes the record before it listens.
    fn hold_itself(&self) -> io::Result<KeeperBound> {
        // A process that leads a group already is in no caller's hands and cannot start a session.
        let _ = rustix::process::setsid();
        let mut record = tempfile::NamedTempFile::new_in(&self.folder)?;
        record.write_all(own_image()?.as_bytes())?;
        record.persist(self.folder.join("keeper.own"))?;
        Ok(KeeperBound::Own(self.ceiling()))
    }

    /// A keeper that held itself here and was killed may have left its record.
    fn held_by_scope(&self) -> io::Result<KeeperBound> {
        match fs::remove_file(self.folder.join("keeper.own")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(KeeperBound::Scope(self.ceiling())),
        }
    }

    /// The executable that the keeper of this folder recorded, when it holds itself.
    fn own_instance(&self) -> io::Result<Option<String>> {
        let record = match fs::File::open(self.folder.join("keeper.own")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            record => record?,
        };
        let mut instance = String::new();
        record.take(64).read_to_string(&mut instance)?;
        Ok(Some(instance))
    }
}

/// What holds the keeper and all of its servers under the memory ceiling.
pub(in crate::session) enum KeeperBound {
    /// A scope of the user's service manager, which kills at the ceiling.
    Scope(NonZeroU64),
    /// The keeper itself, on a machine where no service manager can hold it.
    Own(NonZeroU64),
}

/// Whether the machine has no service manager that can hold a scope, as macOS, a container and a
/// session without a user manager have none.
fn no_native_scope(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::Unsupported
    )
}

pub(in crate::session) fn keeper(program: &Path, folder: &Path) -> io::Result<Child> {
    let unit = KeptUnit::prepare(folder)?;
    match unit.launcher(program).and_then(UserScope::spawn) {
        Err(error) if no_native_scope(&error) => spawn_detached(unit.command(program)?),
        started => started,
    }
}

/// Holds this keeper in a native scope, or by itself where the machine has none.
pub(in crate::session) fn enter_keeper_scope(folder: &Path) -> io::Result<KeeperBound> {
    let unit = KeptUnit::prepare(folder)?;
    let entered = unit
        .launcher(&std::env::current_exe()?)
        .and_then(|scope| match scope.contains_process(std::process::id()) {
            Ok(true) => unit.held_by_scope(),
            Ok(false) => Err(scope.enter()),
            Err(error) => Err(error),
        });
    match entered {
        Err(error) if no_native_scope(&error) => unit.hold_itself(),
        entered => entered,
    }
}

/// Whether the keeper of `folder` is held under its ceiling and runs this same executable.
pub(in crate::session) fn keeper_isolated(folder: &Path) -> io::Result<bool> {
    let unit = KeptUnit::prepare(folder)?;
    if let Some(instance) = unit.own_instance()? {
        same_image(&instance, &own_image()?)?;
        return Ok(true);
    }
    let pid = keeper_pid(&unit.folder)?;
    let isolated = unit
        .launcher(&std::env::current_exe()?)?
        .contains_process(pid)?;
    if isolated {
        same_image(
            &ait_process::executable_instance(pid)?.to_string(),
            &own_image()?,
        )?;
    }
    Ok(isolated)
}

fn own_image() -> io::Result<String> {
    ait_process::executable_instance(std::process::id()).map(|image| image.to_string())
}

fn same_image(keeper: &str, caller: &str) -> io::Result<()> {
    if keeper != caller {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "keeper_image_mismatch: this explicit keeper directory belongs to another Code Belt executable; select a separate CODE_BELT_KEEPER_DIR or use the default version-scoped keeper",
        ));
    }
    Ok(())
}

fn keeper_pid(folder: &Path) -> io::Result<u32> {
    let mut pid = String::new();
    fs::File::open(folder.join("keeper.pid"))?
        .take(32)
        .read_to_string(&mut pid)?;
    pid.trim()
        .parse()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid keeper PID record"))
}
