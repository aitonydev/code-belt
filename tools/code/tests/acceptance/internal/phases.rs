//! The measurement of the phases of one question on a real repository. It is of the tier
//! acceptance: the lead runs it, with its data named in
//! variables. It is a module of the crate because it reads the time of each phase, which the
//! crate keeps to itself.
use code_contract::{Refs, Selector, WorkspacePath};

use super::tests::name;
use super::{Admission, Code, Phases};

/// The instrument of the measured loop for one question: the time of each phase. It reads
/// three variables and prints one line of JSON, so it runs on a real repository with no
/// path in the source: `cargo nextest run --cargo-profile release --locked -p code
/// -P acceptance --no-capture -E 'test(the_phases_of_one_question)'`, with `tsrs` on `PATH`. It
/// fails and names the variable when one is not set.
#[test]
fn the_phases_of_one_question() {
    let variable = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("set {name} for this measurement"));
    let root = variable("CODE_BELT_PHASES_ROOT");
    let target = variable("CODE_BELT_PHASES_TARGET");
    let (path, symbol) = target
        .split_once('#')
        .expect("CODE_BELT_PHASES_TARGET is path#Name");
    let line = std::env::var("CODE_BELT_PHASES_LINE").ok().map(|line| {
        line.parse()
            .expect("CODE_BELT_PHASES_LINE is a line number")
    });
    let request = Refs {
        expect: None,
        target: Selector::Symbol {
            file: WorkspacePath::parse(path).expect("a path inside the workspace"),
            name: name(symbol),
            line,
        },
        usage: None,
        depth: None,
    };
    let code = Code::open(&Admission { workspace: root.into(), sessions: crate::SessionPolicy::Call })
        .expect("CODE_BELT_PHASES_ROOT is a folder");
    let mut phases = Phases::host();
    let outcome = code.timed(&request, &|| false, crate::LOAD_BOUND, &mut phases);
    let kind = serde_json::to_value(&outcome).expect("an outcome is JSON")["kind"].clone();
    // A list, so that the phases stay in the order in which they ran.
    let phases: Vec<serde_json::Value> = phases
        .times
        .iter()
        .map(|(phase, time)| serde_json::json!({ "phase": phase, "milliseconds": time.as_secs_f64() * 1000.0 }))
        .collect();
    println!("{}", serde_json::json!({ "kind": kind, "phases": phases }));
    assert_eq!(kind, "answered", "the measured question has an answer");
}
