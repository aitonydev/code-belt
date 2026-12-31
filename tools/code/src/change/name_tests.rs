use super::{is_identifier, reads_a_member};

#[test]
fn a_new_name_is_one_identifier() {
    for name in ["assist", "_x", "Ünïcode1"] {
        assert!(
            is_identifier(name, crate::provider::Language::Rust),
            "{name}"
        );
    }
    for name in ["", "1st", "two words", "a::b", "a-b"] {
        assert!(
            !is_identifier(name, crate::provider::Language::Rust),
            "{name}"
        );
    }
}

#[test]
fn only_a_read_of_a_member_cannot_join_a_name_that_no_type_holds() {
    let reads = |text: &str| {
        let start = text.find("push").expect("the name");
        reads_a_member(text, (start, start + "push".len()))
    };
    for text in [
        "stack.push(1)",
        "stack\n    .push(1)",
        "if (a.push == b) {}",
        "a.push",
    ] {
        assert!(reads(text), "{text}");
    }
    for text in [
        "push(1)",
        "exports.push = f",
        "[...push]",
        "0..push",
        "def push(self):",
    ] {
        assert!(!reads(text), "{text}");
    }
}
