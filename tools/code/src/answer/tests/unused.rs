//! Tests of `unused`: a declaration is unused only on a complete answer that lists nothing.

use super::*;
use crate::answer::{Declared, unused};

fn judge_one_file(declared: Vec<Declared>) -> code_contract::UnusedOutcome {
    unused(
        declared,
        std::collections::BTreeSet::new(),
        Vec::new(),
        1,
        code_contract::UnusedAnswer {
            unused: Vec::new(),
            undecided: Vec::new(),
            unused_files: Vec::new(),
            snapshot: "snapshot".to_owned(),
            providers: Vec::new(),
            framework_uses: Vec::new(),
            compiler_registrations: Vec::new(),
            runnables: Vec::new(),
            limits: Vec::new(),
        },
    )
}

#[test]
fn a_source_compiler_registration_blocks_absence_without_a_text_reference() {
    use code_contract::{CompilerRegistration, CompilerRegistrationKind, Declaration, EvidenceSource, Origin};

    let declaration = Span::new(file("src/store.ts"), position(1, 17), position(1, 22)).expect("declaration span");
    let empty = outcome(vec![], vec![]);
    assert!(crate::answer::refs_answer::nothing_depends(&empty));
    let registered = crate::answer::with_compiler_registrations(
        empty,
        vec![CompilerRegistration {
            kind: CompilerRegistrationKind::GlobalAllocator,
            declaration: declaration.clone(),
            attribute: Span::new(file("src/store.ts"), position(1, 1), position(1, 16)).expect("attribute span"),
            conditional: false,
            origin: Origin {
                source: EvidenceSource::Syntax,
                program: Provider { name: "native-syntax".to_owned(), version: "test".to_owned() },
            },
        }],
    );
    assert!(!crate::answer::refs_answer::nothing_depends(&registered));
    let result = judge_one_file(vec![Declared {
        name: SymbolName::new(vec!["build".to_owned()]).expect("name"),
        declaration: Declaration {
            span: declaration,
            line_text: LineText::new("static build".to_owned()).expect("source line"),
        },
        refs: crate::answer::summarized(registered),
    }]);
    let Outcome::Answered { value, .. } = result else {
        panic!("a registered declaration is used")
    };
    assert_eq!(value.unused, []);
}

#[test]
fn a_declaration_is_unused_only_when_its_answer_is_complete_and_lists_nothing() {
    use code_contract::Declaration;

    let declared = |line: u32, refs: RefsSymbolOutcome| Declared {
        name: SymbolName::new(vec![format!("item{line}")]).expect("a name"),
        declaration: Declaration {
            span: Span::new(file("src/lib.rs"), position(line, 4), position(line, 9)).expect("a span"),
            line_text: LineText::new(format!("fn item{line}")).expect("a line"),
        },
        refs: crate::answer::summarized(refs),
    };
    let gap = || Gap::NoVerdict {
        missing_target: None,
        file: file("src/user.rs"),
        at: vec![position(3, 1)],
        reason: "the provider gave no definition for this identifier".to_owned(),
    };
    // 1: complete and nothing; 2: complete with a reference; 3: incomplete with a reference;
    // 4: incomplete and nothing listed.
    let nothing = outcome(
        vec![("src/store.ts", vec![examined(1, 17, Said::Listed)])],
        vec![],
    );
    let used = outcome(
        vec![("src/user.ts", vec![examined(3, 1, Said::Listed)])],
        vec![],
    );
    let used_and_unsure = outcome(
        vec![("src/user.ts", vec![examined(3, 1, Said::Listed)])],
        vec![gap()],
    );
    let unsure = outcome(vec![], vec![gap()]);
    let result = judge_one_file(vec![
        declared(1, nothing),
        declared(2, used),
        declared(3, used_and_unsure),
        declared(4, unsure),
    ]);
    let Outcome::Incomplete { value, coverage } = result else {
        panic!("an undecided declaration makes the answer incomplete");
    };
    let names = |list: &[code_contract::UnusedDeclaration]| {
        list.iter()
            .map(|item| item.name.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&value.unused), ["item1"]);
    assert_eq!(names(&value.undecided), ["item4"]);
    assert_eq!(coverage.population(), 1);
    assert_eq!(coverage.gaps(), [gap()]);
}

#[test]
fn a_cancelled_question_leaves_its_declaration_undecided_and_named() {
    use code_contract::Declaration;

    let declared = Declared {
        name: SymbolName::new(vec!["item1".to_owned()]).expect("a name"),
        declaration: Declaration {
            span: Span::new(file("src/lib.rs"), position(1, 4), position(1, 9)).expect("a span"),
            line_text: LineText::new("fn item1".to_owned()).expect("a line"),
        },
        refs: Outcome::Cancelled {},
    };
    let result = judge_one_file(vec![declared]);
    let Outcome::Incomplete { value, coverage } = result else {
        panic!("a cancelled declaration makes the answer incomplete");
    };
    assert!(
        value.unused.is_empty(),
        "a cancelled declaration is not unused"
    );
    assert_eq!(coverage.population(), 1);
    assert!(matches!(
        coverage.gaps(),
        [Gap::NoVerdict { file, reason, .. }]
            if file.as_str() == "src/lib.rs"
                && reason == "the question of refs was cancelled for this declaration, so it has no verdict"
    ));
}
