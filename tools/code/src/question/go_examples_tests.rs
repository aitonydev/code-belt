use code_contract::{EditRange, SymbolName, WorkspacePath};

use super::{Renaming, TestFile};
use crate::provider::Replacement;

const EXAMPLES: &str = "package set_test\n\nfunc ExampleError_Message() {}\n\nfunc ExampleError_Message_long() {}\n\nfunc ExampleError() {}\n\nfunc ExampleError_Messages() {}\n\nfunc ExampleErrorf() {}\n";

fn renaming(symbol: &[&str], new_name: &str) -> Renaming {
    let name = SymbolName::new(symbol.iter().map(|part| (*part).to_owned()).collect()).expect("a name");
    Renaming::of(&name, new_name)
}

fn test_file(text: &str, own: bool) -> TestFile {
    let file = WorkspacePath::parse("error_test.go").expect("a path");
    TestFile { file, text: text.to_owned(), own }
}

/// The new names that the Examples of the package get, and the number of gaps.
fn followed(symbol: &[&str], new_name: &str) -> (Vec<String>, usize) {
    let Ok((renamed, gaps)) = renaming(symbol, new_name).in_file(&test_file(EXAMPLES, true), None) else {
        panic!("the names are followed");
    };
    (
        renamed.into_iter().map(|edit| edit.new_text).collect(),
        gaps.len(),
    )
}

#[test]
fn a_method_renames_its_examples_and_their_suffixed_forms_only() {
    let (names, gaps) = followed(&["Error", "Message"], "Text");
    assert_eq!(names, ["ExampleError_Text", "ExampleError_Text_long"]);
    assert_eq!(gaps, 0);
}

#[test]
fn a_type_renames_the_examples_of_its_methods_too() {
    let (names, _) = followed(&["Error"], "Fault");
    assert_eq!(
        names,
        [
            "ExampleFault_Message",
            "ExampleFault_Message_long",
            "ExampleFault",
            "ExampleFault_Messages"
        ]
    );
}

#[test]
fn an_example_that_cannot_name_a_small_letter_is_a_gap() {
    let (names, gaps) = followed(&["Error", "Message"], "text");
    assert_eq!(names, Vec::<String>::new());
    assert_eq!(gaps, 2);
}

#[test]
fn an_example_of_another_package_is_renamed_only_when_the_rename_edits_inside_it() {
    let examples = "package o_test\n\nfunc ExampleError_Message() { use.Message() }\n\nfunc ExampleError_Message_other() {}\n";
    let test = test_file(examples, false);
    let at = examples.find("use.Message").expect("the call") + "use.".len();
    let place = |offset| crate::pattern::position_of(examples, offset);
    let span = EditRange::new(test.file.clone(), place(at), place(at + "Message".len())).expect("a range");
    let edits = vec![Replacement { span, new_text: "Text".to_owned() }];
    let Ok((renamed, gaps)) = renaming(&["Error", "Message"], "Text").in_file(&test, Some(&edits)) else {
        panic!("the names are followed");
    };
    assert_eq!(gaps.len(), 0);
    let names: Vec<_> = renamed.iter().map(|edit| edit.new_text.as_str()).collect();
    assert_eq!(names, ["ExampleError_Text"]);
}
