use serde_json::{Value, json};

use super::{capture, project};
use code_contract::{ProbeRuntime, RuntimeInput, RuntimeRefusal, RuntimeSide, WorkspacePath};

fn input(run: &str, prefix: &str) -> RuntimeInput {
    RuntimeInput {
        capture: WorkspacePath::parse("capture.json").expect("a relative capture"),
        run: run.to_owned(),
        source_root: Some(prefix.to_owned()),
    }
}

fn project_runs(data: &Value, name: &str, baseline: Option<&str>, watch: &[&str]) -> Value {
    let current = input(name, "/recorded");
    let baseline = baseline.map(|name| input(name, "/recorded"));
    let request = ProbeRuntime { current, baseline, watch: watch.iter().map(ToString::to_string).collect() };
    let bytes = serde_json::to_vec(data).expect("a capture");
    let current = capture::decode(&bytes, name, RuntimeSide::Current).expect("a run");
    let baseline = request
        .baseline
        .as_ref()
        .map(|input| capture::decode(&bytes, &input.run, RuntimeSide::Baseline).expect("a baseline"));
    let outcome = project(&request, &current, baseline.as_ref()).expect("an outcome");
    serde_json::to_value(outcome).expect("a wire outcome")
}

fn pause(file: &str, value: &Value) -> Value {
    json!({
        "set_breakpoint": {"success": true, "file": file, "line": 4, "requestedLine": 4, "verified": false},
        "start_debugging": {
            "success": true, "state": "paused", "data": {"reason": "breakpoint"},
            "location": {"file": file, "line": 4},
            "snapshot": {"frames": [{"file": file, "line": 4}, {"file": file, "line": 23}], "locals": value},
            "context": {"lineContent": "PRIVATE_SOURCE_CANARY"}
        },
        "close_debug_session": {"success": true},
        "evaluate_expression": {"success": true, "result": "PRIVATE_EVALUATION_CANARY"}
    })
}

#[test]
fn runtime_distinguishes_verified_zero_from_unbound_and_moved() {
    let run = json!({"control": {
        "start_debugging": {"success": true, "state": "stopped", "exitCode": 0, "unhitBreakpoints": [
            {"file": "/recorded/a.js", "line": 6, "verified": true},
            {"file": "/recorded/b.js", "line": 6, "verified": false},
            {"file": "/recorded/c.js", "line": 9, "requestedLine": 6, "verified": true}
        ]},
        "list_breakpoints": {"success": true, "breakpoints": [
            {"file": "/recorded/a.js", "line": 6, "requestedLine": 6, "verified": true, "verifiedBy": "adapter"},
            {"file": "/recorded/b.js", "line": 6, "requestedLine": 6, "verified": false},
            {"file": "/recorded/c.js", "line": 9, "requestedLine": 6, "verified": true, "verifiedBy": "adapter"}
        ]}
    }});
    let result = project_runs(&run, "control", None, &[]);
    let sites = result["value"]["current"]["sites"]
        .as_array()
        .expect("three sites");
    assert_eq!(result["kind"], "incomplete");
    assert_eq!(result["coverage"]["population"], 3);
    assert_eq!(sites[0]["observation"]["kind"], "verified_zero");
    assert_eq!(sites[1]["observation"]["kind"], "unbound");
    assert_eq!(sites[2]["observation"]["kind"], "unresolved");
    assert_eq!(sites[2]["requested"]["line"], 6);
    assert_eq!(sites[2]["bound"]["line"], 9);
}

#[test]
fn runtime_keeps_a_positive_stop_and_compares_displays_without_exposing_them() {
    let sample = |count| {
        let file = "/recorded/src/main.rs";
        let mut run = pause(file, &json!({"count": count, "unchanged": "7"}));
        run["get_local_variables"] = json!({
            "success": true, "frame": {"file":file, "line":4},
            "variables": [
                {"name":"count", "value":count, "variablesReference":0, "expandable":false},
                {"name":"unchanged", "value":"7", "variablesReference":0, "expandable":false}
            ]
        });
        run
    };
    let run = json!({
        "before": sample("PRIVATE_VALUE_1"),
        "after": sample("PRIVATE_VALUE_2")
    });
    let result = project_runs(
        &run,
        "after",
        Some("before"),
        &["count", "unchanged", "missing"],
    );
    assert_eq!(result["kind"], "incomplete");
    assert_eq!(result["value"]["current"]["end"], "unknown");
    assert_eq!(
        result["value"]["current"]["sites"][0]["observation"],
        json!({
            "kind": "hit", "actual": {"file":"src/main.rs","line":4}, "caller": {"file":"src/main.rs","line":23},
            "locals":["recorded", "recorded", "missing"]
        })
    );
    assert_eq!(
        result["value"]["comparisons"],
        json!([{
            "at": {"file":"src/main.rs","line":4}, "sameObservationKind": true,
            "locals": ["different_display", "same_display", "unknown"]
        }])
    );
    let output = result.to_string();
    assert!(!output.contains("PRIVATE_"));
    assert!(!output.contains("/recorded"));
}

#[test]
fn runtime_shadows_and_wrong_mapping_do_not_supply_comparable_values() {
    let mut shadow = pause("/recorded/entry.js", &json!({"value": "FLATTENED"}));
    shadow["get_local_variables"] = json!({
        "success": true, "frame": {"file":"/recorded/entry.js", "line":4},
        "variables": [
            {"name":"value", "value":"OUTER", "variablesReference":0, "expandable":false},
            {"name":"value", "value":"INNER", "variablesReference":0, "expandable":false},
            {"name":"object", "value":"EXPANDABLE", "variablesReference":1, "expandable":true}
        ]
    });
    let run = json!({"shadow": shadow, "external": pause("/recorded-extra/entry.js", &json!({"value":"DO_NOT_RETURN"}))});
    let result = project_runs(&run, "shadow", Some("external"), &["value", "object"]);
    assert_eq!(
        result["value"]["current"]["sites"][0]["observation"]["locals"],
        json!(["ambiguous", "missing"])
    );
    assert_eq!(
        result["value"]["baseline"]["sites"][0]["requested"]["file"],
        Value::Null
    );
    assert_eq!(result["value"]["comparisons"], json!([]));
    assert!(!result.to_string().contains("recorded-extra"));
}

#[test]
fn runtime_needs_a_normal_exit_and_exact_adapter_binding_to_prove_zero() {
    let summary = |exit_code, verified| {
        json!({
            "start_debugging": {"success": true, "state": "stopped", "exitCode": exit_code, "unhitBreakpoints": [
                {"file": "/recorded/a.js", "line": 6, "verified": true}
            ]},
            "list_breakpoints": {"success": true, "breakpoints": [
                {"file": "/recorded/a.js", "line": 6, "verified": verified, "verifiedBy": "adapter"}
            ]}
        })
    };
    let run = json!({"crash": summary(1, true), "noBinding": summary(0, false), "normal": summary(0, true)});
    for name in ["crash", "noBinding"] {
        let result = project_runs(&run, name, None, &[]);
        assert_eq!(
            result["value"]["current"]["sites"][0]["observation"]["kind"],
            "unresolved"
        );
        assert_eq!(result["kind"], "incomplete");
    }
    let normal = project_runs(&run, "normal", None, &[]);
    assert_eq!(normal["kind"], "answered");
    assert_eq!(
        normal["value"]["current"]["sites"][0]["observation"]["kind"],
        "verified_zero"
    );
}

#[test]
fn runtime_refuses_malformed_or_duplicate_selected_run_without_raw_diagnostics() {
    let side = RuntimeSide::Current;
    let malformed = br#"{"picked":{"start_debugging":{"success":"PRIVATE_CANARY"}}}"#;
    let duplicate = br#"{"picked":{"success":true},"picked":{"success":true}}"#;
    for bytes in [malformed.as_slice(), duplicate.as_slice()] {
        assert_eq!(
            capture::decode(bytes, "picked", side).err(),
            Some(RuntimeRefusal::InvalidCapture { run: side })
        );
    }
    assert_eq!(
        capture::decode(br#"{"other":[]}"#, "picked", side).err(),
        Some(RuntimeRefusal::RunNotFound { run: side })
    );
}

#[test]
fn runtime_refuses_conflicting_terminal_replies() {
    assert_conflicting(&json!({"start_debugging":{"success":true,"state":"stopped","exitCode":0,"data":{"exitCode":1}}}));
}

#[test]
fn runtime_refuses_duplicate_keys_in_a_flat_snapshot() {
    let side = RuntimeSide::Current;
    let bytes = br#"{"run":{"start_debugging":{"success":true,"snapshot":{"frames":[],"locals":{"v":"PRIVATE_BEFORE","v":"PRIVATE_AFTER"}}}}}"#;
    let outcome = capture::decode(bytes, "run", side);
    assert_eq!(
        outcome.err(),
        Some(RuntimeRefusal::InvalidCapture { run: side })
    );
}

#[test]
fn runtime_does_not_pair_an_unhit_relocation_with_an_exact_binding_on_the_same_line() {
    let data = json!({"picked": {
        "start_debugging": {"success": true, "state": "stopped", "exitCode": 0, "unhitBreakpoints": [
            {"file": "/recorded/a.js", "line": 9, "requestedLine": 6, "verified": true}
        ]},
        "list_breakpoints": {"success": true, "breakpoints": [
            {"file": "/recorded/a.js", "line": 9, "requestedLine": 9, "verified": true, "verifiedBy": "adapter"}
        ]}
    }});
    let result = project_runs(&data, "picked", None, &[]);
    assert_eq!(result["kind"], "incomplete");
    let sites = result["value"]["current"]["sites"]
        .as_array()
        .expect("two sites");
    assert_eq!(sites.len(), 2);
    assert_eq!(sites[0]["requested"]["line"], 6);
    assert_eq!(sites[1]["requested"]["line"], 9);
    assert_eq!(sites[1]["observation"]["kind"], "unresolved");
}

#[test]
fn runtime_does_not_attribute_a_stop_to_a_breakpoint_known_only_from_a_later_listing() {
    let mut run = pause("/recorded/a.js", &json!({}));
    run.as_object_mut()
        .expect("retained replies")
        .remove("set_breakpoint");
    run["list_breakpoints"] = json!({"success": true, "breakpoints": [
        {"file": "/recorded/a.js", "line": 4, "verified": true, "verifiedBy": "adapter"}
    ]});
    assert_unresolved(&run);
}

#[test]
fn runtime_requires_a_set_reply_to_name_the_line_where_the_breakpoint_stopped() {
    let mut run = pause("/recorded/a.js", &json!({}));
    run["set_breakpoint"]["line"] = json!(9);
    assert_unresolved(&run);
}

#[test]
fn runtime_refuses_a_paused_reply_with_terminal_evidence() {
    let mut run = pause("/recorded/a.js", &json!({}));
    run["start_debugging"]["exitCode"] = json!(0);
    assert_conflicting(&run);
}

fn assert_unresolved(run: &Value) {
    let result = project_runs(&json!({"picked":run}), "picked", None, &[]);
    assert_eq!(
        result["value"]["current"]["sites"][0]["observation"]["kind"],
        "unresolved"
    );
}

fn assert_conflicting(run: &Value) {
    let side = RuntimeSide::Current;
    let bytes = serde_json::to_vec(&json!({"picked":run})).expect("a capture");
    let replies = capture::decode(&bytes, "picked", side).expect("a decodable run");
    let outcome = super::observation::observe(&replies, Some("/recorded"), side, &[]);
    assert_eq!(
        outcome.err(),
        Some(RuntimeRefusal::ConflictingReplies { run: side })
    );
}

#[test]
fn runtime_does_not_fall_back_to_a_bare_launch_for_a_malformed_reply_group() {
    let bytes = br#"{"picked":{"start_debugging":{"success":"bad"},"success":true,"state":"stopped","exitCode":0}}"#;
    let side = RuntimeSide::Current;
    assert_eq!(
        capture::decode(bytes, "picked", side).err(),
        Some(RuntimeRefusal::InvalidCapture { run: side })
    );
}

#[test]
fn runtime_keeps_flattened_and_truncated_values_out_of_display_comparisons() {
    let file = "/recorded/a.js";
    let mut before = pause(file, &json!({"value": "SAME_PREFIX"}));
    let mut after = pause(file, &json!({"value": "SAME_PREFIX"}));
    before["start_debugging"]["snapshot"]["truncation"] = json!("1 value(s) cut");
    after["get_local_variables"] = json!({
        "success": true, "frame": {"file":file, "line":4},
        "variables": [{"name":"value", "value":"SAME_PREFIX", "variablesReference":0, "expandable":false, "truncated":true}]
    });
    let data = json!({"before":before, "after":after, "flat":pause(file, &json!({"value":"SAME_PREFIX"}))});
    let cut = project_runs(&data, "after", Some("before"), &["value"]);
    assert_eq!(cut["value"]["comparisons"][0]["locals"], json!(["unknown"]));
    let flat = project_runs(&data, "flat", Some("flat"), &["value"]);
    assert_eq!(
        flat["value"]["current"]["sites"][0]["observation"]["locals"],
        json!(["recorded"])
    );
    assert_eq!(
        flat["value"]["comparisons"][0]["locals"],
        json!(["unknown"])
    );
}

#[test]
fn runtime_does_not_compare_displays_from_a_later_stop_at_the_same_line() {
    let file = "/recorded/a.js";
    let mut before = pause(file, &json!({"value": "BEFORE"}));
    let mut after = pause(file, &json!({"value": "AFTER"}));
    for run in [&mut before, &mut after] {
        run["get_local_variables"] = json!({
            "success": true, "frame": {"file":file, "line":4},
            "variables": [{"name":"value", "value":"LATER", "variablesReference":0, "expandable":false}]
        });
    }
    let result = project_runs(
        &json!({"before":before, "after":after}),
        "after",
        Some("before"),
        &["value"],
    );
    assert_eq!(
        result["value"]["comparisons"][0]["locals"],
        json!(["unknown"])
    );
}

#[test]
fn runtime_cannot_bind_a_structured_local_to_the_launch_when_execution_resumed() {
    let file = "/recorded/a.js";
    let mut run = pause(file, &json!({"value": "SAME"}));
    run["get_local_variables"] = json!({
        "success": true, "frame": {"file":file, "line":4},
        "variables": [{"name":"value", "value":"SAME", "variablesReference":0, "expandable":false}]
    });
    run["continue_execution"] = json!({"success":true, "state":"running"});
    let result = project_runs(&json!({"picked":run}), "picked", Some("picked"), &["value"]);
    assert_eq!(
        result["value"]["comparisons"][0]["locals"],
        json!(["unknown"])
    );
}

#[test]
fn runtime_does_not_emit_a_credential_embedded_in_a_mapped_path() {
    let credential = format!("ghp_{}", "a".repeat(36));
    let file = format!("/recorded/{credential}/main.js");
    let result = project_runs(
        &json!({"picked":pause(&file, &json!({}))}),
        "picked",
        None,
        &[],
    );
    assert_eq!(
        result["value"]["current"]["sites"][0]["requested"]["file"],
        Value::Null
    );
    assert!(!result.to_string().contains(&credential));
}

#[test]
fn runtime_withholds_line_attribution_when_a_function_breakpoint_may_have_stopped() {
    let mut run = pause("/recorded/a.js", &json!({}));
    run["list_breakpoints"] = json!({"success": true, "breakpoints": [], "functionBreakpoints": [{"verified":true}]});
    assert_unresolved(&run);
}

#[test]
fn runtime_withholds_a_hit_if_the_landing_and_top_frame_disagree() {
    let mut run = pause("/recorded/a.js", &json!({}));
    run["start_debugging"]["snapshot"]["frames"][0]["line"] = json!(9);
    assert_unresolved(&run);
}
