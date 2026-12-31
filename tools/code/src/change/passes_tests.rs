use std::collections::BTreeMap;

use super::{Searched, settle_rules};
use code_contract::{ChangeRefusal, Edit, EditRange, LanguageName, Refusal, WorkspacePath};

#[test]
fn an_expanding_rewrite_stops_at_the_source_file_byte_budget() {
    let file = WorkspacePath::parse("src/main.rs").expect("a file");
    let source = "fn main() {}";
    let texts = BTreeMap::from([(file.clone(), source.to_owned())]);
    let labels = vec!["growth".to_owned()];
    let outcome = settle_rules(
        LanguageName::Rust,
        &labels,
        texts,
        Vec::new(),
        false,
        |_, _, _| {
            let span = EditRange::new(
                file.clone(),
                crate::pattern::position_of(source, 0),
                crate::pattern::position_of(source, source.len()),
            )
            .expect("the source span");
            Ok(Searched {
                edits: BTreeMap::from([(
                    file.clone(),
                    vec![Edit { span, new_text: " ".repeat(16 * 1024 * 1024 + 1) }],
                )]),
                gaps: Vec::new(),
                population: 1,
            })
        },
    );
    assert!(
        matches!(outcome, Err(crate::Ending::Refused(Refusal::ChangeRefused {
        why: ChangeRefusal::UnsupportedWriter { reason }
    })) if reason == "rewriting src/main.rs exceeds the source-file byte budget")
    );
}
