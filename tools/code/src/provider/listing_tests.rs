use std::collections::BTreeMap;

use code_contract::WorkspacePath;

use super::{Listed, Question, listed_only};
use crate::workspace::{Candidate, occurrence_at};

#[test]
fn a_listed_place_that_the_search_did_not_find_becomes_an_occurrence() {
    let text = "import { greet as hello } from './named';\nconst mark = \"😀\"; hello(); hello();\n";
    // The provider lists the local name three times: line 0 from unit 18, and line 1 from
    // units 19 and 28. The emoji before them is two units and one character.
    let places = BTreeMap::from([((0, 18), 23), ((1, 19), 24), ((1, 28), 33)]);
    let found = listed_only(text, &places, &[]).expect("every place is in the text");
    let read: Vec<(u32, u32, u32, &str)> = found
        .iter()
        .map(|occurrence| {
            (
                occurrence.position.line.get(),
                occurrence.position.column.get(),
                occurrence.end_column.get(),
                &text[occurrence.start_byte..occurrence.end_byte],
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (1, 19, 24, "hello"),
            (2, 19, 24, "hello"),
            (2, 28, 33, "hello")
        ]
    );
    // A place after the end of its line, and a place on a line that the file does not have.
    assert!(listed_only(text, &BTreeMap::from([((0, 40), 99)]), &[]).is_err());
    assert!(listed_only(text, &BTreeMap::from([((7, 0), 5)]), &[]).is_err());
}

#[test]
fn only_a_listed_place_that_is_no_declaration_is_a_use_of_the_target() {
    let text = "const a = 1;\na;\n";
    let declaration = occurrence_at(text, 6, 7).expect("the declaration");
    let call = occurrence_at(text, 13, 14).expect("the use");
    let file = WorkspacePath::parse("src/a.ts").expect("a path");
    let candidate = Candidate {
        text: text.to_owned().into(),
        digest: blake3::hash(text.as_bytes()),
        occurrences: vec![declaration.clone(), call.clone()],
        bindings: Vec::new(),
        calls: BTreeMap::new(),
        imports: Vec::new(),
    };
    let candidates = BTreeMap::from([(file.clone(), candidate)]);
    let declarations = [declaration.clone()];
    let stop = || false;
    let question = Question {
        target_file: &file,
        name: "a",
        declarations: &declarations,
        candidates: &candidates,
        projection: crate::provider::Projection::Existence,
        view: None,
        stop: &stop,
    };
    let mut listed = Listed::default();
    listed
        .0
        .entry(file.clone())
        .or_default()
        .insert(declaration.place(), 7);
    assert!(
        listed.first_use(&question).is_none(),
        "the declaration alone is no use"
    );
    listed
        .0
        .values_mut()
        .for_each(|places| _ = places.insert(call.place(), 2));
    let (source, at) = listed.first_use(&question).expect("a use");
    assert_eq!(source, &file);
    assert_eq!(at.place(), call.place());
}
