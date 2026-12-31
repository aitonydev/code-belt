use code_contract::{ChangeGap, WorkspacePath};

use super::failed_put_back;
use crate::change::target::Replace;

#[test]
fn a_published_replace_is_listed_as_restored_with_unsettled_staging() {
    let file = WorkspacePath::parse("src/first.rs").expect("a receipt path");
    let failure = failed_put_back(
        file.clone(),
        Replace::Published("staging remains".to_owned()),
    );

    assert_eq!(
        failure.restored.as_ref().map(WorkspacePath::as_str),
        Some(file.as_str())
    );
    let ChangeGap::StagingUnsettled { file: unsettled, reason } = &failure.gap else {
        panic!("published bytes are recorded as restored and unsettled");
    };
    assert_eq!(unsettled.as_str(), file.as_str());
    assert_eq!(reason, "staging remains");
    assert_eq!(
        failure.later_reason,
        "not put back after an earlier stop: staging remains"
    );
}
