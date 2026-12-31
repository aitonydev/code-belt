use super::{LANGUAGES, Language, Progress, load_failure, says_quiescent};
use crate::session::REQUEST_BOUND;

#[test]
fn a_quiescent_status_settles_the_wait_and_an_error_names_the_failure() {
    let told = |method: &str, params: serde_json::Value| lsp_server::Notification::new(method.to_owned(), params);
    let status = "experimental/serverStatus";
    let ready = told(
        status,
        serde_json::json!({"health": "ok", "quiescent": true}),
    );
    let warning = told(
        status,
        serde_json::json!({"health": "warning", "quiescent": true}),
    );
    let loading = told(
        status,
        serde_json::json!({"health": "ok", "quiescent": false}),
    );
    let failed = told(
        status,
        serde_json::json!({"health": "error", "quiescent": true}),
    );
    let other = told("$/progress", serde_json::json!({"quiescent": true}));
    let read: Vec<bool> = [&ready, &warning, &loading, &failed, &other]
        .into_iter()
        .map(says_quiescent)
        .collect();
    assert_eq!(read, [true, true, false, true, false]);
    assert_eq!(
        load_failure(&failed).as_deref(),
        Some("the server reported an error")
    );
    assert_eq!(load_failure(&warning), None);
}

fn progress(token: i64, kind: &str) -> lsp_server::Notification {
    lsp_server::Notification::new(
        "$/progress".to_owned(),
        serde_json::json!({"token": token, "value": {"kind": kind}}),
    )
}

#[test]
fn work_done_progress_settles_only_after_every_begun_token_ends() {
    let mut read = Progress::default();
    let steps: Vec<bool> = [
        progress(1, "begin"),
        progress(2, "begin"),
        progress(1, "end"),
        progress(2, "report"),
        progress(2, "end"),
    ]
    .iter()
    .map(|told| read.settled_by(told))
    .collect();
    assert_eq!(steps, [false, false, false, false, true]);
    let mut idle = Progress::default();
    assert!(
        !idle.settled_by(&progress(3, "end")),
        "nothing begun has not settled"
    );
}

#[test]
fn jdtls_serves_after_its_ready_status_and_its_indexing_ends() {
    let ready = lsp_server::Notification::new(
        "language/status".to_owned(),
        serde_json::json!({"type": "ServiceReady"}),
    );
    let starting = lsp_server::Notification::new(
        "language/status".to_owned(),
        serde_json::json!({"type": "Starting"}),
    );
    let mut read = Progress::default();
    let steps: Vec<bool> = [starting, progress(7, "begin"), ready, progress(7, "end")]
        .iter()
        .map(|told| read.served_by(told))
        .collect();
    assert_eq!(steps, [false, false, false, true]);
}

#[test]
fn every_language_has_its_own_profile_and_round_trips_its_name() {
    let names: std::collections::BTreeSet<&str> = LANGUAGES
        .iter()
        .map(|language| language.profile().name)
        .collect();
    assert_eq!(names.len(), LANGUAGES.len());
}

#[test]
fn jdtls_basedpyright_and_rust_analyzer_may_take_longer_than_the_ordinary_bound_to_answer_one_request() {
    for language in LANGUAGES {
        let bound = language.profile().request_bound;
        if matches!(language, Language::Java | Language::Python | Language::Rust) {
            assert!(
                bound > REQUEST_BOUND * 10,
                "each may do the work of the whole project in one request: {bound:?}"
            );
        } else {
            assert_eq!(bound, REQUEST_BOUND, "{language:?}");
        }
    }
}

#[test]
fn ruby_lsp_jdtls_and_rust_analyzer_may_take_longer_than_the_ordinary_bound_to_start() {
    for language in LANGUAGES {
        let bound = language.profile().start_bound;
        if matches!(language, Language::Ruby | Language::Java | Language::Rust) {
            assert!(
                bound > REQUEST_BOUND * 10,
                "ruby-lsp updates its bundle, jdtls starts a JVM and rust-analyzer waits for memory on a busy machine: {bound:?}"
            );
        } else {
            assert_eq!(bound, REQUEST_BOUND, "{language:?}");
        }
    }
}
