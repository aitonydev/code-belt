use super::support::{assert_wire, at, number, path};
use code_contract::{ChangeSet, EvidenceSource, Freshness, GitRevision, LanguageName, Refusal, Selector, SymbolName};
use serde_json::json;

#[test]
fn every_evidence_source_has_a_wire_name() {
    let names = [
        "syntax",
        "exact_syntax",
        "language_provider",
        "convention_source",
        "module_graph",
        "structural_matcher",
        "index",
    ];
    assert_eq!(EvidenceSource::all().len(), names.len());
    for (source, wire) in EvidenceSource::all().zip(names) {
        assert_wire(&source, json!(wire));
    }
}

#[test]
fn every_language_and_format_has_a_wire_name() {
    use LanguageName::{Bash, Css, Html, JavaScript, Json, Markdown, Python, Rust, Sql, TypeScript, Yaml};
    for (language, wire) in [
        (TypeScript, "typescript"),
        (JavaScript, "javascript"),
        (Rust, "rust"),
        (Python, "python"),
        (Bash, "bash"),
        (Html, "html"),
        (Css, "css"),
        (Sql, "sql"),
        (Json, "json"),
        (Yaml, "yaml"),
        (Markdown, "markdown"),
    ] {
        assert_wire(&language, json!(wire));
    }
}

#[test]
fn every_freshness_value_names_what_it_knows_about_the_content() {
    let snapshot = "5c86a8f".to_owned();
    for (value, wire) in [
        (Freshness::Live {}, json!({"kind":"live"})),
        (
            Freshness::Fresh { snapshot: snapshot.clone() },
            json!({"kind":"fresh","snapshot":"5c86a8f"}),
        ),
        (
            Freshness::Stale { snapshot, changed: vec![path("src/main.ts")] },
            json!({"kind":"stale","snapshot":"5c86a8f","changed":["src/main.ts"]}),
        ),
        (Freshness::Pending {}, json!({"kind":"pending"})),
    ] {
        assert_wire(&value, wire);
    }
}

#[test]
fn selectors_name_one_kind_of_target_on_the_wire() {
    let file = path("src/main.ts");
    let cases = [
        (
            Selector::Place { file: file.clone(), at: at(12, 9) },
            json!({"kind":"place","file":"src/main.ts","at":{"line":12,"column":9}}),
        ),
        (
            Selector::File { file: file.clone() },
            json!({"kind":"file","file":"src/main.ts"}),
        ),
        (
            Selector::Anchor { file: path("docs/plan.md"), anchor: "sessions".to_owned() },
            json!({"kind":"anchor","file":"docs/plan.md","anchor":"sessions"}),
        ),
        (
            Selector::Span { file, first: number(10), last: number(12) },
            json!({"kind":"span","file":"src/main.ts","first":10,"last":12}),
        ),
        (
            Selector::Folder { folder: path("src") },
            json!({"kind":"folder","folder":"src"}),
        ),
        (
            Selector::Snippet { language: "bash".to_owned() },
            json!({"kind":"snippet","language":"bash"}),
        ),
    ];
    for (target, wire) in cases {
        assert_eq!(target.symbol(), Err(Refusal::SymbolTargetRequired {}));
        assert_wire(&target, wire);
    }
    assert_wire(
        &Refusal::SymbolTargetRequired {},
        json!({"kind":"symbol_target_required"}),
    );
}

#[test]
fn change_sets_name_staged_changes_a_range_or_workspace_files() {
    let base = GitRevision::try_from("main~2".to_owned()).unwrap();
    let head = GitRevision::try_from("HEAD".to_owned()).unwrap();
    assert_eq!(base.as_str(), "main~2");
    assert_wire(&ChangeSet::Staged {}, json!({"kind":"staged"}));
    assert_wire(
        &ChangeSet::Range { base, head },
        json!({"kind":"range","base":"main~2","head":"HEAD"}),
    );
    assert_wire(
        &ChangeSet::Files { files: vec![path("src/main.ts")] },
        json!({"kind":"files","files":["src/main.ts"]}),
    );
    assert_wire(
        &ChangeSet::Symbol {
            file: path("src/mail.ts"),
            name: SymbolName::new(vec!["Mailer".to_owned(), "send".to_owned()]).unwrap(),
            line: None,
        },
        json!({"kind":"symbol","file":"src/mail.ts","name":["Mailer","send"],"line":null}),
    );
    for text in ["", "--all", "HEAD\0", "HEAD\n"] {
        assert!(serde_json::from_value::<GitRevision>(json!(text)).is_err());
    }
    let outside = json!({"kind":"files","files":["../outside.ts"]});
    assert!(serde_json::from_value::<ChangeSet>(outside).is_err());
    let empty_name = json!({"kind":"symbol","file":"src/mail.ts","name":[],"line":null});
    assert!(serde_json::from_value::<ChangeSet>(empty_name).is_err());
}
