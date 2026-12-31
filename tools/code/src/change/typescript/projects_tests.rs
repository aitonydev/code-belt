//! The config that the compiler prints for a project, with the bytes that it printed.

use super::project_config;

#[test]
fn a_config_that_is_not_utf8_refuses_rather_than_renaming_a_reference() {
    let stdout = b"{\"references\":[{\"path\":\"../caf\xE9\"}]}".to_vec();
    assert!(project_config(&["tsc".to_owned()], stdout).is_err());
}

#[test]
fn a_utf8_config_is_read() {
    let stdout = br#"{"references":[{"path":"../lib"}]}"#.to_vec();
    let Ok(config) = project_config(&["tsc".to_owned()], stdout) else {
        panic!("a UTF-8 config must parse");
    };
    assert_eq!(config.references.len(), 1);
}
