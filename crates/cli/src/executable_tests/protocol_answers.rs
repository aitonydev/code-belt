use std::num::NonZeroUsize;

use super::cli::*;
use super::protocol::*;
use super::support::*;
use crate::conclusion::Conclusion;
use crate::executable::Executable;

fn protocol_tool() -> Executable<'static> {
    Executable::new(protocol_contract, build())
        .about("Answers in an outside protocol")
        .request_limit(NonZeroUsize::new(LIMIT).unwrap())
        .bind::<HeadersCli>(headers)
}

#[test]
fn a_definition_with_a_protocol_form_has_no_fault() {
    assert_eq!(protocol_tool().faults(), Vec::<String>::new());
}

#[test]
fn a_complete_answer_in_the_protocol_form_is_the_document_alone() {
    let options = call(
        &protocol_tool(),
        &["proto", "headers", "--member", "ada", "--form", "protocol"],
        b"",
    );
    let request = call(
        &protocol_tool(),
        &["proto", "headers", "--form", "protocol", "--request", "-"],
        br#"{"member":"ada"}"#,
    );
    let document = Conclusion { stdout: "{\"Authorization\":\"Bearer t-ada\"}".to_owned(), stderr: String::new(), exit: 0 };
    assert_eq!(options, document);
    assert_eq!(request, document);
}
