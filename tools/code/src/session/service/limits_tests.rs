//! The rules of the keeper's settings from the environment, each with the value that decides it.

use std::env::VarError;

use super::parse_setting;

#[test]
fn an_absent_setting_takes_its_default() {
    assert_eq!(
        parse_setting(
            "CODE_BELT_KEEPER_INFLIGHT",
            Err(VarError::NotPresent),
            8_u32
        ),
        Ok(8)
    );
}

#[test]
fn a_setting_that_is_a_number_is_read() {
    assert_eq!(
        parse_setting("CODE_BELT_KEEPER_INFLIGHT", Ok("12".to_owned()), 8_u32),
        Ok(12)
    );
}

#[test]
fn a_present_setting_that_is_not_a_number_is_an_error_naming_it() {
    let refused = parse_setting("CODE_BELT_KEEPER_INFLIGHT", Ok("eight".to_owned()), 8_u32);
    let Err(message) = refused else {
        panic!("a present, non-numeric setting must be refused, not defaulted: {refused:?}");
    };
    assert!(message.contains("CODE_BELT_KEEPER_INFLIGHT"), "{message}");
    assert!(message.contains("eight"), "{message}");
}

#[test]
fn an_empty_setting_is_an_error_not_the_default() {
    let refused = parse_setting("CODE_BELT_KEEPER_CAP", Ok(String::new()), 4_u32);
    assert!(
        refused.is_err(),
        "an empty value must be refused: {refused:?}"
    );
}

#[test]
fn a_setting_that_is_not_unicode_is_an_error_not_the_default() {
    let refused = parse_setting(
        "CODE_BELT_KEEPER_IDLE_SECONDS",
        Err(VarError::NotUnicode(std::ffi::OsString::from("\u{1}"))),
        600_u64,
    );
    assert!(
        refused.is_err(),
        "a present, non-unicode value must be refused: {refused:?}"
    );
}
