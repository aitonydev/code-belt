use code_contract::ChangeGap;

use super::Compiler;

#[test]
fn the_preferred_compiler_runs_in_its_fast_mode_and_leaves_no_gap() {
    let compiler = Compiler::from_availability(true, None);
    assert_eq!(compiler.words, ["tsrs", "--fast"]);
    assert!(compiler.fallback.is_none());
}

#[test]
fn without_the_preferred_compiler_the_released_one_runs_and_the_gap_says_so() {
    let compiler = Compiler::from_availability(false, None);
    assert_eq!(compiler.words, ["tsc"]);
    assert_eq!(
        compiler.fallback,
        Some(ChangeGap::CheckerFallback {
            wanted: "tsrs".to_owned(),
            used: "tsc".to_owned(),
            reason: "tsrs is not on the PATH".to_owned(),
        })
    );
}
