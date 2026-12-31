//! The walk of a call chain, with its questions given as data: the rules of the levels need no server.

use std::collections::HashMap;
use std::num::NonZeroU32;

use ait_core::{Missing, Outcome};
use code_contract::{ChainEnd, ChainNode, Gap, LinkStatus, Position, Refusal, Span, SymbolName, WorkspacePath};

use super::{Call, Step, step, walk};
use crate::Ending;

fn number(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).expect("a number from 1")
}

fn decl(name: &str) -> ChainNode {
    ChainNode::Declaration {
        file: WorkspacePath::parse("src/calls.ts").expect("a path"),
        name: SymbolName::new(vec![name.to_owned()]).expect("a name"),
        line: number(1),
    }
}

fn call(to: ChainNode, line: u32) -> Call {
    let file = WorkspacePath::parse("src/calls.ts").expect("a path");
    let at = |column| Position { line: number(line), column: number(column) };
    Call { to, site: Span::new(file, at(1), at(5)).expect("a span") }
}

/// A question that answers from a table: each declaration names the calls that link to it.
fn table<'a>(links: &[(&'a str, &'a [&'a str])]) -> impl FnMut(&ChainNode, NonZeroU32) -> Result<Step, Ending> + 'a {
    let links: HashMap<&str, &[&str]> = links.iter().copied().collect();
    // Every call site of the table is a place of its own.
    let mut line = 10;
    move |node, _| {
        let name = match node {
            ChainNode::Declaration { name, .. } => name.to_string(),
            ChainNode::Module { .. } | ChainNode::External { .. } => String::new(),
        };
        let calls = links
            .get(name.as_str())
            .map_or(&[][..], |callers| *callers)
            .iter()
            .map(|caller| {
                line += 1;
                call(decl(caller), line)
            })
            .collect();
        Ok(Step { calls, gaps: Vec::new() })
    }
}

/// The question of the root: the calls that link to the target.
fn root_step(calls: &[&str]) -> Step {
    Step {
        calls: calls
            .iter()
            .zip(20_u32..)
            .map(|(caller, line)| call(decl(caller), line))
            .collect(),
        gaps: Vec::new(),
    }
}

fn walked(target: &str, first_calls: &[&str], links: &[(&str, &[&str])], depth: u32) -> super::Walked {
    walk(
        &decl(target),
        root_step(first_calls),
        number(depth),
        table(links),
    )
    .unwrap_or_else(|_| panic!("the walk of {target} ends"))
}

fn statuses(level: &code_contract::ChainLevel) -> Vec<(String, LinkStatus)> {
    level
        .links
        .iter()
        .map(|link| (label(&link.node), link.status))
        .collect()
}

fn label(node: &ChainNode) -> String {
    match node {
        ChainNode::Declaration { name, .. } => name.to_string(),
        ChainNode::Module { .. } => "<module>".to_owned(),
        ChainNode::External { spelling } => spelling.clone(),
    }
}

#[test]
fn a_declaration_the_chain_already_holds_is_a_cycle_and_is_not_walked_again() {
    // T is called by A; A is called by B and by T; B is called by A.
    let result = walked("T", &["A"], &[("A", &["B", "T"]), ("B", &["A"])], 5);
    let levels = &result.chain.levels;
    assert_eq!(
        levels.len(),
        3,
        "T, then A, then B; the third level is the last one"
    );
    assert_eq!(
        statuses(&levels[1]),
        vec![
            ("B".to_owned(), LinkStatus::Walk {}),
            ("T".to_owned(), LinkStatus::Cycle {})
        ]
    );
    assert_eq!(
        statuses(&levels[2]),
        vec![("A".to_owned(), LinkStatus::Cycle {})]
    );
    assert_eq!(result.chain.end, ChainEnd::Exhausted {});
}

#[test]
fn a_walk_stops_at_the_depth_it_is_asked_and_says_so() {
    // T <- A <- B <- C, asked for two levels: B is named but not walked.
    let result = walked("T", &["A"], &[("A", &["B"]), ("B", &["C"])], 2);
    let levels = &result.chain.levels;
    assert_eq!(levels.len(), 2);
    assert_eq!(
        statuses(&levels[1]),
        vec![("B".to_owned(), LinkStatus::Walk {})]
    );
    assert_eq!(result.chain.end, ChainEnd::AtDepth { depth: number(2) });
    assert_eq!(levels[1].asked.len(), 1, "level two asked A");
}

#[test]
fn a_declaration_called_by_two_asked_declarations_is_one_link_with_both_parents() {
    // T <- A and T <- B; A and B are both called by C.
    let result = walked("T", &["A", "B"], &[("A", &["C"]), ("B", &["C"])], 3);
    let second = &result.chain.levels[1];
    assert_eq!(second.links.len(), 1, "C is one link");
    let link = &second.links[0];
    assert_eq!(link.from, vec![decl("A"), decl("B")]);
    assert_eq!(link.sites.len(), 2, "each call site is kept");
}

#[test]
fn a_module_is_a_leaf_that_is_never_walked() {
    let result = walk(
        &decl("T"),
        Step {
            calls: vec![call(
                ChainNode::Module { file: WorkspacePath::parse("src/x.ts").expect("a path") },
                3,
            )],
            gaps: Vec::new(),
        },
        number(4),
        table(&[]),
    )
    .unwrap_or_else(|_| panic!("the walk ends"));
    assert_eq!(
        statuses(&result.chain.levels[0]),
        vec![("<module>".to_owned(), LinkStatus::Leaf {})]
    );
    assert_eq!(result.chain.end, ChainEnd::Exhausted {});
}

#[test]
fn a_gap_that_several_steps_share_is_named_once() {
    let shared = Gap::UnreadableFile {
        file: WorkspacePath::parse("src/calls.ts").expect("a path"),
        reason: "Permission denied".to_owned(),
    };
    let ask = |_: &ChainNode, _: NonZeroU32| Ok(Step { calls: Vec::new(), gaps: vec![shared.clone()] });
    let result = walk(
        &decl("T"),
        Step { calls: vec![call(decl("A"), 2), call(decl("B"), 3)], gaps: vec![shared.clone()] },
        number(3),
        ask,
    )
    .unwrap_or_else(|_| panic!("the walk ends"));
    assert_eq!(result.gaps, vec![shared]);
}

#[test]
fn a_cancelled_step_ends_the_walk() {
    let result = walk(
        &decl("T"),
        Step { calls: vec![call(decl("A"), 2)], gaps: Vec::new() },
        number(3),
        |_, _| Err(Ending::Cancelled),
    );
    assert!(matches!(result, Err(Ending::Cancelled)));
}

#[test]
fn an_incomplete_step_keeps_its_calls_and_names_itself_beside_its_gaps() {
    let gap = Gap::UnreadableFile {
        file: WorkspacePath::parse("src/calls.ts").expect("a path"),
        reason: "Permission denied".to_owned(),
    };
    let outcome: Outcome<(), Gap, Refusal> = Outcome::settle((), 3, vec![gap.clone()]);
    let found = step(number(2), &decl("A"), Ok(outcome), |&()| {
        vec![call(decl("B"), 4)]
    })
    .unwrap_or_else(|_| panic!("the step is answered"));
    assert_eq!(found.calls.len(), 1, "the calls it found are kept");
    assert_eq!(found.gaps.len(), 2);
    assert!(matches!(
        &found.gaps[0],
        Gap::ChainStep { depth, name, .. } if *depth == number(2) && name.to_string() == "A"
    ));
    assert_eq!(found.gaps[1], gap);
}

#[test]
fn a_refused_or_unavailable_step_is_a_gap_that_names_its_declaration() {
    let refused = step(
        number(3),
        &decl("A"),
        Err(Ending::Refused(Refusal::SymbolTargetRequired {})),
        |&()| Vec::new(),
    )
    .unwrap_or_else(|_| panic!("the step is answered"));
    assert!(refused.calls.is_empty());
    assert!(matches!(&refused.gaps[..], [Gap::ChainStep { depth, .. }] if *depth == number(3)));

    let unavailable = step(
        number(3),
        &decl("A"),
        Err(Ending::Unavailable(Missing {
            what: "the provider".to_owned(),
            get_it_with: "install it".to_owned(),
        })),
        |&()| Vec::new(),
    )
    .unwrap_or_else(|_| panic!("the step is answered"));
    assert!(matches!(&unavailable.gaps[..], [Gap::ChainStep { .. }]));
}

#[test]
fn a_cancelled_outcome_of_a_step_ends_the_walk() {
    let cancelled: Outcome<(), Gap, Refusal> = Outcome::Cancelled {};
    assert!(step(number(2), &decl("A"), Ok(cancelled), |&()| Vec::new()).is_err());
    assert!(
        step(number(2), &decl("A"), Err(Ending::Cancelled), |&()| {
            Vec::new()
        })
        .is_err()
    );
}
