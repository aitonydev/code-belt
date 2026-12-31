//! The installed native protocol, before any public runnable mapping.

use super::rust_fixture;
use crate::clock::Monotonic;
use crate::provider::{LOAD_BOUND, Language, Provider};
use crate::session::{Budget, SETTLEMENT};
use crate::{Admission, Code, SessionPolicy};
use ait_core::Outcome;
use code_contract::{Limit, Refs, Selector, SymbolName, WorkspacePath};

#[test]
fn native_runnable_projection_protects_main_and_test_but_keeps_ordinary_sibling_absence() {
    let root = rust_fixture();
    std::fs::write(
        root.path().join("src/lib.rs"),
        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn registered_test() {}\n    #[test]\n    fn r#move() {}\n}\n",
    )
    .expect("test source");
    std::fs::write(
        root.path().join("src/main.rs"),
        "fn main() {}\nfn unused_sibling() {}\npub fn r#type() -> u8 { 42 }\npub fn call() -> u8 { /* λ */ r#type() }\n// r#type\n",
    )
    .expect("binary source");
    let code =
        Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call }).expect("admitted copy");
    let ask = |file: &str, parts: Vec<&str>| {
        let request = Refs {
            expect: None,
            target: Selector::Symbol {
                file: WorkspacePath::parse(file).expect("file"),
                name: SymbolName::new(parts.into_iter().map(str::to_owned).collect()).expect("name"),
                line: None,
            },
            usage: None,
            depth: None,
        };
        code.refs(&request, || false)
    };
    for (file, parts, runnable) in [
        ("src/main.rs", vec!["main"], true),
        ("src/lib.rs", vec!["tests", "registered_test"], true),
        ("src/lib.rs", vec!["tests", "move"], true),
        ("src/main.rs", vec!["unused_sibling"], false),
    ] {
        let outcome = ask(file, parts);
        let (Outcome::Answered { value, .. } | Outcome::Incomplete { value, .. }) = &outcome else {
            panic!("native read must retain evidence: {outcome:?}")
        };
        assert_eq!(value.references, []);
        assert_eq!(value.runnables.len(), usize::from(runnable), "{outcome:?}");
        assert_eq!(value.nothing_depends_on_the_symbol(), !runnable);
        assert!(value.limits.contains(&Limit::UnlocatedRunnablesNotLinked));
        if !runnable {
            assert!(matches!(outcome, Outcome::Answered { .. }), "{outcome:?}");
        }
    }
    let outcome = ask("src/main.rs", vec!["type"]);
    let Outcome::Answered { value, .. } = outcome else {
        panic!("a raw function name must agree with the compiler: {outcome:?}");
    };
    assert_eq!(value.references.len(), 1);
    let call = &value.references[0];
    assert_eq!(call.alias, None);
    assert_eq!(call.usage, code_contract::Usage::Call);
    assert_eq!(call.span.to_string(), "src/main.rs:4:31");
    let declaration = &value.symbol.declarations()[0];
    assert_eq!(declaration.span.to_string(), "src/main.rs:3:8");
    assert_eq!(value.others.len(), 2);
}

#[test]
fn native_runnables_report_locations_for_a_test_and_a_binary_entry() {
    let root = rust_fixture();
    let sources = [
        (
            "src/lib.rs",
            "#[cfg(test)]\nmod tests {\n    #[test]\n    fn registered_test() {}\n}\n",
        ),
        ("src/main.rs", "fn main() {}\n"),
    ];
    for (file, text) in sources {
        std::fs::write(root.path().join(file), text).expect("runnable source");
    }
    let mut provider = Provider::start(
        root.path(),
        Language::Rust.profile(),
        LOAD_BOUND,
        &|| false,
        &Monotonic,
    )
    .unwrap_or_else(|_| panic!("the native Rust owner starts"));
    let mut answers = Vec::new();
    for (file, text) in sources {
        let file = WorkspacePath::parse(file).expect("fixture path");
        let values = provider
            .native_runnables(&file, text, None, &|| false)
            .unwrap_or_else(|_| panic!("native runnable request answers"));
        eprintln!(
            "native runnable wire {file}: {}",
            serde_json::to_string(&values).expect("safe wire fields")
        );
        answers.push(values);
        let position = match file.as_str() {
            "src/lib.rs" => lsp_types::Position::new(3, 7),
            _ => lsp_types::Position::new(0, 3),
        };
        let selected = provider
            .native_runnables(&file, text, Some(position), &|| false)
            .unwrap_or_else(|_| panic!("selected native runnable request answers"));
        eprintln!(
            "native runnable selected {file}: {}",
            serde_json::to_string(&selected).expect("safe selected fields")
        );
        answers.push(selected);
    }
    assert!(matches!(
        provider.end(Budget::after(SETTLEMENT)),
        crate::session::SessionEnd::Settled
    ));
    for values in answers {
        assert!(!values.is_empty(), "the source has a native runnable");
    }
}
