//! Where the receipts of applied changes live. The folder is the user's state folder, and a relative
//! value never locates it.

use std::path::PathBuf;

use super::Receipts;

/// The receipts folder that `locate` gives for the two values, or nothing when it refuses.
fn folder(state: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    Receipts::locate(state.map(PathBuf::from), home.map(PathBuf::from))
        .ok()
        .map(|receipts| receipts.root)
}

#[test]
fn an_absolute_state_folder_holds_the_receipts() {
    assert_eq!(
        folder(Some("/state"), Some("/home/u")),
        Some(PathBuf::from("/state/code-belt/receipts"))
    );
}

#[test]
fn a_relative_state_folder_is_ignored_and_home_is_used() {
    assert_eq!(
        folder(Some("state"), Some("/home/u")),
        Some(PathBuf::from("/home/u/.local/state/code-belt/receipts"))
    );
}

#[test]
fn a_relative_home_locates_no_folder() {
    assert_eq!(folder(None, Some("home/u")), None);
}

#[test]
fn without_either_value_no_receipt_can_be_kept() {
    assert_eq!(folder(None, None), None);
}
