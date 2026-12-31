use ait_core::{CLIENT_FAILURE_EXIT, EXPECTATION_NOT_MET_EXIT, OutcomeKind, PROTOCOL_ERROR_EXIT, exit_code};

#[test]
fn each_outcome_kind_has_its_contract_exit_code() {
    let table: Vec<(&str, u8)> = OutcomeKind::ALL
        .iter()
        .map(|kind| (kind.as_str(), exit_code(*kind)))
        .collect();
    assert_eq!(
        table,
        vec![
            ("answered", 0),
            ("incomplete", 2),
            ("refused", 3),
            ("cancelled", 130),
            ("unavailable", 4),
        ]
    );
}

#[test]
fn no_two_endings_share_an_exit_code() {
    let mut codes: Vec<u8> = OutcomeKind::ALL
        .iter()
        .map(|kind| exit_code(*kind))
        .collect();
    codes.push(PROTOCOL_ERROR_EXIT);
    codes.push(CLIENT_FAILURE_EXIT);
    codes.push(EXPECTATION_NOT_MET_EXIT);
    let count = codes.len();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), count);
    assert_eq!(
        (
            PROTOCOL_ERROR_EXIT,
            CLIENT_FAILURE_EXIT,
            EXPECTATION_NOT_MET_EXIT
        ),
        (64, 70, 1)
    );
}
