use code_contract::GeneratedEvidenceReason;

use super::verify_file;

const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn checker_admission_hashes_the_regular_file_bytes_against_the_expected_digest() {
    let root = tempfile::tempdir().expect("checker closure");
    let path = root.path().join("checker.ts");
    std::fs::write(&path, "abc").expect("the independent SHA-256 test vector");
    assert_eq!(verify_file(&path, ABC_SHA256), Ok(()));
    assert_eq!(
        verify_file(&path, &"0".repeat(64)),
        Err(GeneratedEvidenceReason::ObservationMismatch)
    );
    std::fs::write(&path, "abd").expect("changed closure bytes");
    assert_eq!(
        verify_file(&path, ABC_SHA256),
        Err(GeneratedEvidenceReason::ObservationMismatch)
    );
    std::fs::write(&path, vec![b'a'; 1_000_000]).expect("bytes spanning many reads");
    assert_eq!(
        verify_file(
            &path,
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        ),
        Ok(())
    );
}

#[test]
fn checker_admission_keeps_missing_paths_links_and_non_regular_files_distinct() {
    let root = tempfile::tempdir().expect("checker closure");
    let path = root.path().join("checker.ts");
    assert_eq!(
        verify_file(&path, ABC_SHA256),
        Err(GeneratedEvidenceReason::ObservationMissing)
    );
    std::fs::write(&path, "abc").expect("valid target bytes");
    let link = root.path().join("alias.ts");
    std::os::unix::fs::symlink(&path, &link).expect("a symbolic link");
    assert_eq!(
        verify_file(&link, ABC_SHA256),
        Err(GeneratedEvidenceReason::ObservationMismatch)
    );
    assert_eq!(
        verify_file(root.path(), ABC_SHA256),
        Err(GeneratedEvidenceReason::ObservationMismatch)
    );
    // rustix creates no FIFO on Apple targets.
    #[cfg(not(target_vendor = "apple"))]
    {
        let fifo = root.path().join("fifo.ts");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &fifo,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR,
            0,
        )
        .expect("a FIFO");
        assert_eq!(
            verify_file(&fifo, ABC_SHA256),
            Err(GeneratedEvidenceReason::ObservationMismatch)
        );
    }
}
