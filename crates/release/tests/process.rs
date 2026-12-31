#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "fixtures and their assertions fail the test directly"
)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Cursor, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use ait_core::program::{ArchiveForm, InstallToolsGap, Platform, ReleaseFile, Sha256, ToolName, ToolPin};
use ait_process::program::{ProgramError, Store};
use ait_release::{Fetch, Package, install, install_package};
use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256 as Sha256Hasher};
use zip::write::SimpleFileOptions;

const PROGRAM_DIGEST_FILE: &str = ".ait-program.sha256";

const URL: &str = "https://releases.invalid/tool.archive";
const PROGRAM: &str = "bin/tool";
const PROGRAM_BYTES: &[u8] = b"#!/bin/sh\nprintf '  tool 1.2.3  \nsecond line\n'\n";

struct TestFetch {
    archive: PathBuf,
    calls: AtomicUsize,
    failure: Option<String>,
}

impl TestFetch {
    const fn from_file(archive: PathBuf) -> Self {
        Self { archive, calls: AtomicUsize::new(0), failure: None }
    }

    fn failing(reason: &str) -> Self {
        Self { archive: PathBuf::new(), calls: AtomicUsize::new(0), failure: Some(reason.to_owned()) }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Fetch for TestFetch {
    fn open(&self, _url: &str) -> Result<Box<dyn Read + Send>, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(reason) = &self.failure {
            return Err(reason.clone());
        }
        let reader = fs::File::open(&self.archive).map_err(|error| error.to_string())?;
        Ok(Box::new(reader))
    }
}

struct Fixture {
    store_root: PathBuf,
    _store_parent: tempfile::TempDir,
    _release_folder: tempfile::TempDir,
    archive: Vec<u8>,
    pin: ToolPin,
    fetch: TestFetch,
}

/// A fixture whose program is installed, its store, and the path of the program.
fn installed_program() -> (Fixture, Store, PathBuf) {
    let fixture = fixture(ArchiveForm::TarGz, &[(PROGRAM, PROGRAM_BYTES)]);
    let store = Store::at(&fixture.store_root);
    let installed = install(&store, &fixture.pin, Platform::LinuxX64, &fixture.fetch).unwrap();
    (fixture, store, PathBuf::from(installed.path))
}

/// Creates the crate-local test context and two isolated temporary folders.
fn fixture(form: ArchiveForm, entries: &[(&str, &[u8])]) -> Fixture {
    let store_parent = tempfile::tempdir().expect("a temporary store parent is available");
    let release_folder = tempfile::tempdir().expect("a temporary release folder is available");
    let store_root = store_parent.path().join("store");
    let archive = build_archive(form, entries);
    let archive_path = release_folder.path().join("release.archive");
    fs::write(&archive_path, &archive).expect("the temporary archive is written");
    let pin = pin(form, &archive, u64::try_from(archive.len()).unwrap(), None);
    Fixture {
        store_root,
        _store_parent: store_parent,
        _release_folder: release_folder,
        archive,
        pin,
        fetch: TestFetch::from_file(archive_path),
    }
}

fn pin(form: ArchiveForm, archive: &[u8], bytes: u64, digest: Option<String>) -> ToolPin {
    pin_with_version(form, archive, bytes, digest, "1.2.3")
}

fn pin_with_version(form: ArchiveForm, archive: &[u8], bytes: u64, digest: Option<String>, version: &str) -> ToolPin {
    let archive_digest = digest.unwrap_or_else(|| hex_digest(&Sha256Hasher::digest(archive)));
    let release = ReleaseFile::new(
        URL.to_owned(),
        Sha256::new(archive_digest).expect("the pin digest has SHA-256 form"),
        bytes,
        form,
        PROGRAM.to_owned(),
    )
    .expect("the release metadata is valid");
    ToolPin::new(
        ToolName::new("sample-tool").expect("the tool name is valid"),
        version.to_owned(),
        BTreeMap::from([(Platform::LinuxX64, release)]),
    )
    .expect("the tool pin is valid")
}

/// Builds a gzip tar or zip archive containing only the supplied paths and bytes.
fn build_archive(form: ArchiveForm, entries: &[(&str, &[u8])]) -> Vec<u8> {
    match form {
        ArchiveForm::TarGz => {
            let encoder = GzEncoder::new(Vec::new(), Compression::default());
            let mut archive = tar::Builder::new(encoder);
            for (path, bytes) in entries {
                let mut header = tar::Header::new_gnu();
                header.set_size(u64::try_from(bytes.len()).unwrap());
                header.set_mode(0o644);
                header.set_entry_type(tar::EntryType::Regular);
                let raw_path = path.as_bytes();
                assert!(raw_path.len() <= 100, "fixture paths fit a tar name field");
                let name = &mut header.as_mut_bytes()[..100];
                name.fill(0);
                name[..raw_path.len()].copy_from_slice(raw_path);
                header.set_cksum();
                archive
                    .append(&header, Cursor::new(*bytes))
                    .expect("the tar member is added");
            }
            archive
                .into_inner()
                .expect("the tar archive is finished")
                .finish()
                .expect("the gzip archive is finished")
        }
        ArchiveForm::Zip => {
            let cursor = Cursor::new(Vec::new());
            let mut archive = zip::ZipWriter::new(cursor);
            let options = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .unix_permissions(0o644);
            for (path, bytes) in entries {
                archive
                    .start_file(path, options)
                    .expect("the zip member is started");
                archive
                    .write_all(bytes)
                    .expect("the zip member bytes are written");
            }
            archive
                .finish()
                .expect("the zip archive is finished")
                .into_inner()
        }
    }
}

/// Enumerates files below a test store without following links.
fn files_below(folder: &Path) -> io::Result<Vec<PathBuf>> {
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(folder)?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            files.extend(files_below(&entry.path())?);
        } else {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

fn resolved_path(store: &Store, pin: &ToolPin) -> Result<PathBuf, ProgramError> {
    store
        .resolve(pin, Platform::LinuxX64)
        .map(|program| program.path)
}

fn hex_digest(digest: &[u8]) -> String {
    use std::fmt::Write;
    digest.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").unwrap();
        hex
    })
}

fn release_digest(pin: &ToolPin) -> &str {
    pin.files()[&Platform::LinuxX64].sha256().as_str()
}

#[test]
fn right_pins_install_tar_gz_and_zip_programs() {
    for form in [ArchiveForm::TarGz, ArchiveForm::Zip] {
        let fixture = fixture(form, &[(PROGRAM, PROGRAM_BYTES)]);
        let store = Store::at(&fixture.store_root);
        let answer = install(&store, &fixture.pin, Platform::LinuxX64, &fixture.fetch)
            .expect("a release with its pinned digest installs");
        let program = PathBuf::from(&answer.path);
        let expected = fixture
            .store_root
            .join("sample-tool/1.2.3")
            .join(release_digest(&fixture.pin))
            .join("tool");

        assert_eq!(answer.path, expected.to_string_lossy());
        assert_eq!(program, expected);
        assert!(program.is_file());
        assert_eq!(fs::read(&program).unwrap(), PROGRAM_BYTES);
        assert!(fs::metadata(&program).unwrap().permissions().mode() & 0o111 != 0);
        assert!(answer.fetched);
        assert_eq!(fixture.fetch.calls(), 1);
        assert_eq!(
            u64::try_from(fixture.archive.len()).unwrap(),
            fixture.pin.files()[&Platform::LinuxX64].bytes()
        );
    }
}

#[test]
fn a_second_install_reuses_the_intact_program_and_a_changed_one_is_replaced() {
    let fixture = fixture(ArchiveForm::TarGz, &[(PROGRAM, PROGRAM_BYTES)]);
    let store = Store::at(&fixture.store_root);
    let first = install(&store, &fixture.pin, Platform::LinuxX64, &fixture.fetch).unwrap();
    let second = install(&store, &fixture.pin, Platform::LinuxX64, &fixture.fetch).unwrap();

    assert!(first.fetched);
    assert!(!second.fetched);
    assert_eq!(second.path, first.path);
    assert_eq!(fixture.fetch.calls(), 1);

    fs::write(&first.path, b"changed").unwrap();
    let third = install(&store, &fixture.pin, Platform::LinuxX64, &fixture.fetch).unwrap();
    assert!(third.fetched);
    assert_eq!(third.path, first.path);
    assert_eq!(fs::read(&third.path).unwrap(), PROGRAM_BYTES);
    assert_eq!(fixture.fetch.calls(), 2);
}

#[cfg(unix)]
#[test]
fn a_second_link_to_a_program_makes_only_the_next_caller_read_its_bytes() {
    let (fixture, store, program) = installed_program();
    let changed = |path: &Path| {
        let metadata = fs::metadata(path).unwrap();
        (metadata.ctime(), metadata.ctime_nsec())
    };
    let receipt = program.parent().unwrap().join(PROGRAM_DIGEST_FILE);

    // The clock of the file system moves in steps of some milliseconds.
    thread::sleep(std::time::Duration::from_millis(50));
    fs::hard_link(&program, fixture.store_root.join("second")).unwrap();
    assert!(
        changed(&program) > changed(&receipt),
        "the link moves the change time"
    );

    assert_eq!(
        store.verified_path(&fixture.pin, Platform::LinuxX64),
        Ok(program.clone())
    );
    assert!(
        changed(&program) <= changed(&receipt),
        "the receipt is newer again"
    );

    thread::sleep(std::time::Duration::from_millis(50));
    fs::write(&program, b"changed").unwrap();
    assert_eq!(
        store.verified_path(&fixture.pin, Platform::LinuxX64),
        Err(ProgramError::Changed)
    );
    assert!(
        changed(&program) > changed(&receipt),
        "other bytes never renew the receipt"
    );
}

#[test]
fn a_different_release_digest_leaves_no_download_file_or_place() {
    let fixture = fixture(ArchiveForm::TarGz, &[(PROGRAM, PROGRAM_BYTES)]);
    let release = &fixture.pin.files()[&Platform::LinuxX64];
    let expected = if release.sha256().as_str().starts_with('a') {
        format!("b{}", &release.sha256().as_str()[1..])
    } else {
        format!("a{}", &release.sha256().as_str()[1..])
    };
    let wrong_pin = pin(
        ArchiveForm::TarGz,
        &fixture.archive,
        u64::try_from(fixture.archive.len()).unwrap(),
        Some(expected.clone()),
    );
    let found = release_digest(&fixture.pin).to_owned();
    let store = Store::at(&fixture.store_root);

    assert_eq!(
        install(&store, &wrong_pin, Platform::LinuxX64, &fixture.fetch),
        Err(InstallToolsGap::DigestDiffers {
            tool: wrong_pin.name().clone(),
            expected: Sha256::new(expected).unwrap(),
            found: Sha256::new(found).unwrap(),
        })
    );
    assert_eq!(
        files_below(&fixture.store_root).unwrap(),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn an_archive_without_the_named_program_leaves_no_place() {
    for form in [ArchiveForm::TarGz, ArchiveForm::Zip] {
        let fixture = fixture(form, &[("bin/other", b"other")]);
        let store = Store::at(&fixture.store_root);
        assert_eq!(
            install(&store, &fixture.pin, Platform::LinuxX64, &fixture.fetch),
            Err(InstallToolsGap::ProgramMissing { tool: fixture.pin.name().clone(), program: PROGRAM.to_owned() })
        );
        assert_eq!(
            files_below(&fixture.store_root).unwrap(),
            Vec::<PathBuf>::new()
        );
        assert!(
            !fixture
                .store_root
                .join("sample-tool/1.2.3/outside")
                .exists()
        );
    }
}

#[test]
fn only_the_named_program_is_taken_from_archives_with_unsafe_names() {
    for form in [ArchiveForm::TarGz, ArchiveForm::Zip] {
        let fixture = fixture(
            form,
            &[
                (PROGRAM, PROGRAM_BYTES),
                ("../outside", b"outside"),
                ("/absolute", b"absolute"),
            ],
        );
        let store = Store::at(&fixture.store_root);
        let answer = install(&store, &fixture.pin, Platform::LinuxX64, &fixture.fetch).unwrap();
        let program = PathBuf::from(answer.path);
        assert_eq!(fs::read(&program).unwrap(), PROGRAM_BYTES);
        assert_eq!(files_below(&fixture.store_root).unwrap().len(), 2);
        assert!(
            !program
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("outside")
                .exists()
        );
    }
}

#[test]
fn a_release_longer_than_its_pin_is_a_download_failure() {
    let fixture = fixture(ArchiveForm::Zip, &[(PROGRAM, PROGRAM_BYTES)]);
    let shorter = pin(
        ArchiveForm::Zip,
        &fixture.archive,
        u64::try_from(fixture.archive.len()).unwrap() - 1,
        None,
    );
    let store = Store::at(&fixture.store_root);

    assert_eq!(
        install(&store, &shorter, Platform::LinuxX64, &fixture.fetch),
        Err(InstallToolsGap::DownloadFailed {
            tool: shorter.name().clone(),
            url: URL.to_owned(),
            reason: format!(
                "release file exceeds its pinned size of {} bytes",
                fixture.archive.len() - 1
            ),
        })
    );
    assert_eq!(
        files_below(&fixture.store_root).unwrap(),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn no_platform_file_and_fetch_errors_have_exact_gaps() {
    let fixture = fixture(ArchiveForm::Zip, &[(PROGRAM, PROGRAM_BYTES)]);
    let store = Store::at(&fixture.store_root);
    assert_eq!(
        install(&store, &fixture.pin, Platform::MacosArm64, &fixture.fetch),
        Err(InstallToolsGap::NoFileForPlatform { tool: fixture.pin.name().clone(), platform: Platform::MacosArm64 })
    );
    assert_eq!(fixture.fetch.calls(), 0);

    let failing = TestFetch::failing("the test fetch failed");
    assert_eq!(
        install(&store, &fixture.pin, Platform::LinuxX64, &failing),
        Err(InstallToolsGap::DownloadFailed {
            tool: fixture.pin.name().clone(),
            url: URL.to_owned(),
            reason: "the test fetch failed".to_owned(),
        })
    );
    assert_eq!(failing.calls(), 1);
    assert_eq!(
        files_below(&fixture.store_root).unwrap(),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn a_version_that_is_not_one_path_component_cannot_escape_the_store() {
    let fixture = fixture(ArchiveForm::TarGz, &[(PROGRAM, PROGRAM_BYTES)]);
    assert_eq!(
        ToolPin::new(
            fixture.pin.name().clone(),
            "../outside".to_owned(),
            fixture.pin.files().clone()
        ),
        Err("tool pin sample-tool version is not one path part".to_owned())
    );
}

#[test]
fn state_tracks_absence_program_changes_and_record_changes() {
    let fixture = fixture(ArchiveForm::TarGz, &[(PROGRAM, PROGRAM_BYTES)]);
    let store = Store::at(&fixture.store_root);
    assert_eq!(
        resolved_path(&store, &fixture.pin),
        Err(ProgramError::Absent)
    );

    let installed = install(&store, &fixture.pin, Platform::LinuxX64, &fixture.fetch).unwrap();
    let program = PathBuf::from(installed.path);
    assert_eq!(resolved_path(&store, &fixture.pin), Ok(program.clone()));

    fs::write(&program, b"changed").unwrap();
    assert_eq!(
        resolved_path(&store, &fixture.pin),
        Err(ProgramError::Changed)
    );
    fs::write(&program, PROGRAM_BYTES).unwrap();
    fs::remove_file(program.parent().unwrap().join(PROGRAM_DIGEST_FILE)).unwrap();
    assert_eq!(
        resolved_path(&store, &fixture.pin),
        Err(ProgramError::Changed)
    );

    fs::remove_dir_all(program.parent().unwrap()).unwrap();
    assert_eq!(
        resolved_path(&store, &fixture.pin),
        Err(ProgramError::Absent)
    );
}

#[test]
fn an_installed_program_that_cannot_be_read_is_kept_and_not_reinstalled() {
    for part in ["program", "receipt", "folder"] {
        let (fixture, store, program) = installed_program();
        let folder = program.parent().unwrap().to_path_buf();
        let (locked, reported) = match part {
            "program" => (program.clone(), program.clone()),
            "receipt" => (
                folder.join(PROGRAM_DIGEST_FILE),
                folder.join(PROGRAM_DIGEST_FILE),
            ),
            _ => (folder, program.clone()),
        };
        let original_mode = fs::metadata(&locked).unwrap().permissions();
        let inode = fs::metadata(&program).unwrap().ino();

        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        assert!(
            fs::File::open(&locked).is_err(),
            "the fixture needs a {part} this user cannot read, so the test must not run as root"
        );
        let refused = install(&store, &fixture.pin, Platform::LinuxX64, &fixture.fetch);
        let resolved = resolved_path(&store, &fixture.pin);
        fs::set_permissions(&locked, original_mode).unwrap();

        assert_eq!(
            resolved,
            Err(ProgramError::Unreadable { path: reported, kind: io::ErrorKind::PermissionDenied }),
            "the unreadable {part} is reported with its path"
        );
        assert!(
            refused.is_err(),
            "an install that cannot be read is reported, not replaced: {refused:?}"
        );
        assert_eq!(fixture.fetch.calls(), 1);
        assert_eq!(fs::metadata(&program).unwrap().ino(), inode);
        assert_eq!(fs::read(&program).unwrap(), PROGRAM_BYTES);
    }
}

#[test]
fn eight_concurrent_installs_publish_one_complete_place() {
    let fixture = fixture(ArchiveForm::TarGz, &[(PROGRAM, PROGRAM_BYTES)]);
    let store = Store::at(&fixture.store_root);
    let results = thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..8 {
            let store = store.clone();
            let pin = &fixture.pin;
            let fetch = &fixture.fetch;
            workers.push(scope.spawn(move || install(&store, pin, Platform::LinuxX64, fetch)));
        }
        workers
            .into_iter()
            .map(|worker| worker.join().expect("an install thread completes").unwrap())
            .collect::<Vec<_>>()
    });
    let path = PathBuf::from(&results[0].path);

    assert!(results.iter().all(|result| result.path == results[0].path));
    assert_eq!(fs::read(&path).unwrap(), PROGRAM_BYTES);
    assert_eq!(
        fs::read_dir(fixture.store_root.join("sample-tool/1.2.3"))
            .unwrap()
            .count(),
        1
    );
    assert_eq!(resolved_path(&store, &fixture.pin).unwrap(), path);
}

#[test]
fn an_absent_program_has_no_path() {
    let fixture = fixture(ArchiveForm::TarGz, &[]);
    let store = Store::at(&fixture.store_root);
    assert_eq!(
        resolved_path(&store, &fixture.pin),
        Err(ProgramError::Absent)
    );
}

#[test]
fn first_use_admits_the_expected_version_and_refuses_a_different_one() {
    let correct = fixture(ArchiveForm::Zip, &[(PROGRAM, PROGRAM_BYTES)]);
    let incorrect = fixture(
        ArchiveForm::Zip,
        &[(PROGRAM, b"#!/bin/sh\nprintf 'tool 9.0.0\n1.2.3\n'\n")],
    );
    let platform = Platform::LinuxX64;
    let store = Store::at(&correct.store_root);
    let installed = install(&store, &correct.pin, platform, &correct.fetch).unwrap();
    let checked = store.resolve(&correct.pin, platform).unwrap();
    assert_eq!(checked.path, Path::new(&installed.path));
    assert_eq!(checked.reported_version, "tool 1.2.3");
    let bad = install(&store, &incorrect.pin, platform, &incorrect.fetch).unwrap();
    assert_eq!(
        store.resolve(&incorrect.pin, platform).unwrap_err(),
        ProgramError::Identity(format!(
            "{} --version reported \"tool 9.0.0\", expected version 1.2.3",
            bad.path
        )),
    );
}

#[test]
fn a_digest_with_the_same_legacy_prefix_does_not_select_the_installed_archive() {
    let fixture = fixture(ArchiveForm::Zip, &[(PROGRAM, PROGRAM_BYTES)]);
    let platform = Platform::LinuxX64;
    let store = Store::at(&fixture.store_root);
    install(&store, &fixture.pin, platform, &fixture.fetch).unwrap();
    let exact = release_digest(&fixture.pin);
    let wrong = if exact.ends_with('a') { 'b' } else { 'a' };
    let expected = format!("{}{wrong}", &exact[..63]);
    let other = pin(
        ArchiveForm::Zip,
        &fixture.archive,
        fixture.archive.len().try_into().unwrap(),
        Some(expected.clone()),
    );
    assert_eq!(
        store.resolve(&other, platform).unwrap_err(),
        ProgramError::Absent
    );
    assert_eq!(
        install(&store, &other, platform, &fixture.fetch).unwrap_err(),
        InstallToolsGap::DigestDiffers {
            tool: fixture.pin.name().clone(),
            expected: Sha256::new(expected).unwrap(),
            found: Sha256::new(exact).unwrap(),
        }
    );
    assert_eq!(files_below(&fixture.store_root).unwrap().len(), 2);
}

/// Publishing renames the staging directory, including its digest receipt.
#[test]
fn the_staging_directory_and_receipt_have_owner_only_permissions() {
    let fixture = fixture(ArchiveForm::Zip, &[(PROGRAM, PROGRAM_BYTES)]);
    let store = Store::at(&fixture.store_root);
    let program = install(&store, &fixture.pin, Platform::LinuxX64, &fixture.fetch).unwrap();
    let directory = Path::new(&program.path).parent().unwrap();
    let permissions = [directory.to_owned(), directory.join(PROGRAM_DIGEST_FILE)]
        .map(|path| fs::metadata(path).unwrap().permissions().mode() & 0o777);
    assert_eq!(permissions, [0o700, 0o600]);
}

/// An archive as the npm registry publishes one, with an entry for each path.
fn package_archive(folder: &Path, files: &[(&str, &[u8])]) -> (PathBuf, Package) {
    let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    for (path, bytes) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(u64::try_from(bytes.len()).unwrap());
        header.set_mode(0o644);
        let name = path.as_bytes();
        header.as_gnu_mut().unwrap().name[..name.len()].copy_from_slice(name);
        header.set_cksum();
        builder.append(&header, *bytes).unwrap();
    }
    let bytes = builder.into_inner().unwrap().finish().unwrap();
    let digest = hex_digest(&Sha256Hasher::digest(&bytes));
    let archive = folder.join("package.tgz");
    fs::write(&archive, &bytes).unwrap();
    let package = Package {
        name: "server",
        version: "1.2.3",
        url: URL,
        sha256: digest.leak(),
        bytes: u64::try_from(bytes.len()).unwrap(),
    };
    (archive, package)
}

#[test]
fn a_package_is_unpacked_whole_and_fetched_once() {
    let folder = tempfile::tempdir().unwrap();
    let (archive, package) = package_archive(
        folder.path(),
        &[
            ("package/index.js", b"run"),
            ("package/dist/lib.js", b"lib"),
        ],
    );
    let store = Store::at(folder.path().join("store"));
    let fetch = TestFetch::from_file(archive);
    let (place, fetched) = install_package(&store, &package, &fetch).unwrap();
    assert!(fetched);
    assert_eq!(fs::read(place.join("index.js")).unwrap(), b"run");
    assert_eq!(fs::read(place.join("dist/lib.js")).unwrap(), b"lib");
    let again = install_package(&store, &package, &fetch).unwrap();
    assert_eq!(again, (place, false));
    assert_eq!(fetch.calls(), 1);
}

#[test]
fn a_package_with_other_bytes_or_a_path_that_leaves_it_installs_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::at(folder.path().join("store"));
    let (archive, package) = package_archive(folder.path(), &[("package/index.js", b"run")]);
    let wrong = Package { sha256: "0", ..package };
    let refused = install_package(&store, &wrong, &TestFetch::from_file(archive))
        .unwrap_err()
        .to_string();
    assert!(refused.contains("the digest"), "{refused}");
    let (archive, escaping) = package_archive(folder.path(), &[("package/../../escaped.js", b"run")]);
    let refused = install_package(&store, &escaping, &TestFetch::from_file(archive))
        .unwrap_err()
        .to_string();
    assert!(refused.contains("unexpected entry"), "{refused}");
    assert!(!store.package("server", "1.2.3").exists());
    assert!(!folder.path().join("store/packages/escaped.js").exists());
}
