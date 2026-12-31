use super::pending_child::wait_for;
use crate::Code;
use crate::provider::Language;
use crate::question::ending::Ending;
use code_contract::{ProviderStage, Refusal};
use std::path::Path;
use std::time::Duration;

pub(super) fn retain_first_provider_owner(code: &Code, root: &Path) -> String {
    let first = code.lease_profile(
        Language::TypeScript.profile(),
        Duration::from_secs(30),
        &|| root.join("ready").is_file(),
    );
    let Err(Ending::Refused(Refusal::ProviderFailed { stage: ProviderStage::Start, detail })) = first else {
        panic!("the first provider must retain its unverified child");
    };
    assert!(
        detail.contains("started but cleanup remains unverified"),
        "{detail}"
    );

    let leader = std::fs::read_to_string(root.join("leader"))
        .expect("the provider recorded its pid")
        .trim()
        .to_owned();
    owns_only(code, &leader);
    leader
}

pub(super) fn refuse_new_start_while_pending(code: &Code, root: &Path, leader: &str) {
    let detail = match code.lease_profile(
        Language::TypeScript.profile(),
        Duration::from_millis(160),
        &|| false,
    ) {
        Err(Ending::Refused(Refusal::ProviderFailed { stage: ProviderStage::Start, detail })) => detail,
        Ok(_) => panic!("a second provider must be refused while cleanup is pending"),
        Err(Ending::Refused(refusal)) => panic!("unexpected refusal: {refusal:?}"),
        Err(Ending::Unavailable(missing)) => panic!("unexpected missing provider: {missing:?}"),
        Err(Ending::Cancelled) => panic!("the pending start was not cancelled"),
    };
    assert!(
        detail.contains("cannot start while earlier provider cleanup is unverified"),
        "{detail}"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("spawns")).expect("the spawn count"),
        "1",
        "the refused start did not launch another provider"
    );
    owns_only(code, leader);

    std::fs::write(root.join("blocked"), b"").expect("signal the parent test");
}

pub(super) fn start_provider_after_release(code: &Code, root: &Path) {
    assert!(
        wait_for(&root.join("release"), Duration::from_secs(60)),
        "the parent releases the escaped child"
    );
    let Ok(provider) = code.lease_profile(
        Language::TypeScript.profile(),
        Duration::from_secs(30),
        &|| false,
    ) else {
        panic!("a new provider starts after the same child settles")
    };
    assert!(
        code.servers.pending().is_empty(),
        "verified cleanup releases the owner"
    );
    provider.give_back(false);
    assert!(
        code.servers.programs().is_empty(),
        "the control provider settled"
    );
}

/// The table keeps one process whose end it did not see, and it is that of `leader`.
fn owns_only(code: &Code, leader: &str) {
    let pending = code.servers.pending();
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert!(
        pending[0].contains(&format!("provider child {leader}")),
        "{pending:?}"
    );
}
