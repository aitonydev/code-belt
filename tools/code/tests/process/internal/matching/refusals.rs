//! The refusals of `match`: a pattern that the pattern rules or its grammar do not admit, and a
//! pattern that does not match its own text.

use ait_core::Outcome;
use code_contract::{CaptureName, CaptureRequirement, LanguageName, MatchRefusal, ModulePath, Pattern, PatternError};

use super::{ask, pattern, workspace};

#[test]
fn a_requirement_on_a_language_that_does_not_resolve_imports_is_refused_when_the_pattern_is_made() {
    let refused = Pattern::new(
        LanguageName::Css,
        "$A",
        vec![CaptureRequirement {
            capture: CaptureName::parse("A").expect("a capture name"),
            module: ModulePath::parse("./a").expect("a module path"),
            declaration: false,
        }],
    );
    assert!(matches!(
        refused,
        Err(PatternError::RequirementUnsupported { language: LanguageName::Css })
    ));
}

#[test]
fn a_sql_pattern_with_a_capture_is_refused_when_the_pattern_is_made() {
    let refused = Pattern::new(LanguageName::Sql, "SELECT $C FROM users", Vec::new());
    assert!(matches!(
        refused,
        Err(PatternError::CapturesUnsupported { language: LanguageName::Sql })
    ));
}

#[test]
fn a_pattern_that_does_not_parse_is_refused_even_when_no_file_uses_it() {
    let root = workspace(&[("src/main.rs", "fn main() {}\n")]);
    let outcome = ask(&root, pattern(LanguageName::Rust, "Some($V", &[]), None);
    assert!(matches!(
        outcome,
        Outcome::Refused { refusal: MatchRefusal::InvalidPattern { .. } }
    ));
}

#[test]
fn a_json_pair_is_refused_as_a_pattern_because_a_pattern_is_one_node() {
    let root = workspace(&[("data/values.json", "{\"a\": 1}\n")]);
    let outcome = ask(&root, pattern(LanguageName::Json, "\"a\": $V", &[]), None);
    assert!(matches!(
        outcome,
        Outcome::Refused { refusal: MatchRefusal::InvalidPattern { .. } }
    ));
}

#[test]
fn a_pattern_that_its_grammar_cannot_express_is_refused_and_is_not_an_answer_with_no_match() {
    // In JSON a metavariable is not a value, so `[$A]` is not an array that can be matched: the
    // pattern does not match its own text, and the answer says so instead of finding nothing.
    let root = workspace(&[("data/list.json", "[1, 2]\n")]);
    let outcome = ask(&root, pattern(LanguageName::Json, "[$A]", &[]), None);
    match outcome {
        Outcome::Refused { refusal: MatchRefusal::InvalidPattern { .. } } => {}
        other => panic!("expected the pattern to be refused, found {other:?}"),
    }
}
