//! Scope admission constructs no child, and diagnostic formatting keeps the environment private.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use ait_process::{ChildCommand, UserScope};

fn command() -> ChildCommand {
    ChildCommand {
        program: "/bin/true".into(),
        args: Vec::new(),
        cwd: "/".into(),
        environment: BTreeMap::from([("FIXTURE_PRIVATE".into(), "private_fixture_value".into())]),
    }
}

#[cfg(target_os = "linux")]
#[test]
fn invalid_scope_names_are_refused_before_any_launch() {
    for name in [
        "",
        ".scope",
        "wrong.service",
        "../other.scope",
        "two\nnames.scope",
        &"x".repeat(129),
    ] {
        let error = UserScope::new(command(), name, "app-heavy.slice", NonZeroU64::MIN).expect_err("invalid scope");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn scope_debug_does_not_expose_the_admitted_environment() {
    let scope = UserScope::new(
        command(),
        "fixture.scope",
        "app-heavy.slice",
        NonZeroU64::MIN,
    )
    .expect("scope description");
    let text = format!("{scope:?}");
    assert!(text.contains("fixture.scope"));
    assert!(!text.contains("FIXTURE_PRIVATE"));
    assert!(!text.contains("private_fixture_value"));
}

#[cfg(not(target_os = "linux"))]
#[test]
fn an_unqualified_native_backend_is_explicitly_unsupported() {
    let error = UserScope::new(
        command(),
        "fixture.scope",
        "app-heavy.slice",
        NonZeroU64::MIN,
    )
    .expect_err("no qualified backend");
    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
    assert!(error.to_string().contains("owned_user_unit_unavailable"));
}

#[cfg(target_os = "linux")]
#[test]
fn invalid_slice_names_are_refused_before_any_launch() {
    for slice in [
        "",
        ".slice",
        "wrong.scope",
        "../other.slice",
        "two\nnames.slice",
        "-.slice",
    ] {
        let error = UserScope::new(command(), "fixture.scope", slice, NonZeroU64::MIN).expect_err("invalid slice");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }
}
