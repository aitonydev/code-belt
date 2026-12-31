//! The preview choice uses clap's grammar and never invokes a writer by default.
use ait_cli::Apply;
use ait_core::Effected;
use clap::Parser;

#[derive(Parser)]
struct Options {
    #[command(flatten)]
    choice: Apply,
}

#[test]
fn planning_never_calls_the_writer() {
    let options = Options::try_parse_from(["probe"]).expect("default options");
    let answer: Result<Effected<Vec<u8>, ()>, ()> = options
        .choice
        .effect(vec![1, 2], |_| panic!("planning must not reach the writer"));
    assert_eq!(answer, Ok(Effected::Planned { plan: vec![1, 2] }));
}

#[test]
fn applying_passes_the_exact_plan_once_and_propagates_a_refusal() {
    let options = Options::try_parse_from(["probe", "--apply"]).expect("apply options");
    let mut writes = 0;
    let answer = options.choice.effect(vec![1, 2], |plan| {
        assert_eq!(plan, vec![1, 2]);
        writes += 1;
        Ok::<_, &str>(3)
    });
    assert_eq!(answer, Ok(Effected::Applied { done: 3 }));
    assert_eq!(writes, 1);
    assert_eq!(
        options.choice.effect((), |()| Err::<(), _>("stale input")),
        Err("stale input")
    );
}
