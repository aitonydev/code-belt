use super::Output;
use crate::change::baseline::Baseline;

/// What `cargo check --message-format=json` printed for a macro error, which has no code, and an
/// error with one, beside the records that are not diagnostics.
const CARGO: &str = concat!(
    r#"{"reason":"compiler-artifact","package_id":"c","target":{"src_path":"/p/src/lib.rs"}}"#,
    "\n",
    r#"{"reason":"compiler-message","target":{"src_path":"/p/src/lib.rs"},"message":{"level":"error","message":"no rules expected `1`","code":null,"spans":[{"file_name":"src/lib.rs","line_start":4,"column_start":17,"is_primary":true}],"rendered":"error: no rules expected `1`"}}"#,
    "\n",
    r#"{"reason":"compiler-message","target":{"src_path":"/p/src/lib.rs"},"message":{"level":"warning","message":"unused","code":null,"spans":[],"rendered":"warning"}}"#,
    "\n",
    r#"{"reason":"compiler-message","target":{"src_path":"/p/src/main.rs"},"message":{"level":"error","message":"can't find crate for `x`","code":{"code":"E0463"},"spans":[],"rendered":"x"}}"#,
    "\n",
    r#"{"reason":"build-finished","success":false}"#,
    "\n",
);

#[test]
fn every_cargo_error_is_one_placed_line_with_or_without_its_code() {
    let printed = Output::Cargo.readable(
        CARGO,
        "error: could not compile `c` (lib) due to 2 previous errors\n",
    );
    assert_eq!(
        printed,
        "src/lib.rs:4:17: error: no rules expected `1`\n/p/src/main.rs:1:1: error[E0463]: can't find crate for `x`\nerror: could not compile `c` (lib) due to 2 previous errors\n"
    );
    assert_eq!(
        super::super::diagnostics::summary(&printed).as_deref(),
        Some("2 errors in 2 files: E0463 ×1, rustc ×1")
    );
}

#[test]
fn a_new_error_without_a_code_is_one_the_change_added() {
    let coded = CARGO
        .lines()
        .nth(3)
        .map_or_else(String::new, |line| format!("{line}\n"));
    let before = Output::Cargo.readable(&coded, "");
    let after = Output::Cargo.readable(CARGO, "");
    assert_eq!(
        Baseline::of(&before).added(&after),
        ["src/lib.rs:4:17: error: no rules expected `1`"]
    );
}

#[test]
fn every_basedpyright_error_is_one_line_with_its_rule_and_its_warnings_are_not_errors() {
    let report = r#"{"version":"1.40.3","generalDiagnostics":[
        {"file":"/p/a.py","severity":"error","message":"Type \"Literal['s']\" is not assignable to declared type \"int\"\n  \"Literal['s']\" is not assignable to \"int\"","range":{"start":{"line":1,"character":9},"end":{"line":1,"character":12}},"rule":"reportAssignmentType"},
        {"file":"/p/b.py","severity":"warning","message":"Unused","range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"rule":"reportUnusedImport"},
        {"file":"/p/b.py","severity":"error","message":"Syntax error"}
    ],"summary":{"errorCount":2}}"#;
    let printed = Output::Basedpyright.readable(report, "");
    assert_eq!(
        printed,
        "  /p/a.py:2:10 - error: Type \"Literal['s']\" is not assignable to declared type \"int\" \"Literal['s']\" is not assignable to \"int\" (reportAssignmentType)\n  /p/b.py:1:1 - error: Syntax error\n"
    );
    assert_eq!(
        super::super::diagnostics::summary(&printed).as_deref(),
        Some("2 errors in 2 files: basedpyright ×1, reportAssignmentType ×1")
    );
}

#[test]
fn output_that_is_not_the_promised_data_is_kept_as_printed() {
    assert_eq!(
        Output::Cargo.readable("not json\n", "boom\n"),
        "not json\nboom\n"
    );
    assert_eq!(
        Output::Basedpyright.readable("Traceback\n", ""),
        "Traceback\n"
    );
}

#[test]
fn a_basedpyright_run_that_only_warns_passes_and_one_with_an_error_or_no_report_does_not() {
    let warned = r#"{"generalDiagnostics":[{"file":"/p/b.py","severity":"warning","message":"Unused"}]}"#;
    let failed = r#"{"generalDiagnostics":[{"file":"/p/b.py","severity":"error","message":"Syntax error"}]}"#;
    let only_warned = |code, stdout| Output::Basedpyright.only_warned(Some(code), stdout);
    assert!(only_warned(1, r#"{"generalDiagnostics":[]}"#));
    assert!(only_warned(1, warned));
    assert!(!only_warned(1, failed));
    assert!(!only_warned(1, "Traceback\n"));
    assert!(!only_warned(3, warned), "3 is a configuration error");
    assert!(!Output::Cargo.only_warned(Some(1), warned));
}
