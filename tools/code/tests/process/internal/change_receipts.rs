//! Receipts on a real disk: who may read them, and which go when all of them pass the budget.

use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use super::Receipts;

#[test]
fn only_the_user_reads_a_receipt_and_the_oldest_go_when_all_pass_the_budget() {
    let state = tempfile::tempdir().expect("a state folder");
    let receipts = Receipts { root: state.path().join("receipts") };
    let mode = |path: &std::path::Path| {
        std::fs::metadata(path)
            .expect("a path")
            .permissions()
            .mode()
            & 0o777
    };
    for (id, days) in [("oldest", 3), ("older", 2), ("today", 0)] {
        let receipt = receipts.create(id).expect("a receipt");
        receipt.keep(0, &[0; 100]).expect("kept bytes");
        let kept = receipt.dir.join("0.bytes");
        assert_eq!((mode(&receipt.dir), mode(&kept)), (0o700, 0o600));
        let now = std::fs::metadata(&receipt.dir)
            .and_then(|dir| dir.modified())
            .expect("a time");
        std::fs::File::options()
            .write(true)
            .open(&kept)
            .and_then(|file| file.set_modified(now - Duration::from_hours(24 * days)))
            .expect("an age");
    }
    let left = |budget| {
        receipts.trim(
            &receipts.root.join("today"),
            budget,
            Duration::from_hours(24),
        );
        ["oldest", "older", "today"].map(|id| receipts.root.join(id).exists())
    };
    assert_eq!(left(300), [true, true, true], "within the budget");
    assert_eq!(left(200), [false, true, true], "the oldest goes first");
    assert_eq!(left(0), [false, false, true], "a recent receipt stays");
}
