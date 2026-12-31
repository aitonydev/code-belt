use super::*;
use code_contract::{EvidenceSource, Provider as ReportedProvider};
use lsp_types::{Position, Range as LspRange};

const SOURCE: &str = "fn main() {}\nfn helper() {}\n";

fn file() -> WorkspacePath {
    WorkspacePath::parse("src/main.rs").expect("file")
}
fn origin() -> Origin {
    Origin {
        source: EvidenceSource::LanguageProvider,
        program: ReportedProvider { name: "rust-analyzer".to_owned(), version: "test".to_owned() },
    }
}
fn native(kind: &str) -> NativeRunnable {
    NativeRunnable {
        kind: kind.to_owned(),
        label: "native fixture".to_owned(),
        location: Some(LocationLink {
            origin_selection_range: None,
            target_uri: crate::provider::uri::uri_of(Path::new("/workspace/src/main.rs")).expect("URI"),
            target_range: LspRange::new(Position::new(0, 0), Position::new(0, 12)),
            target_selection_range: LspRange::new(Position::new(0, 3), Position::new(0, 7)),
        }),
    }
}
fn projected(values: Vec<NativeRunnable>) -> RunnableEvidence {
    project(
        Path::new("/workspace"),
        &file(),
        SOURCE,
        &[
            Declaration { name: 3..7, extent: 0..12 },
            Declaration { name: 16..22, extent: 13..27 },
        ],
        &origin(),
        values,
    )
}

#[test]
fn located_cargo_and_shell_are_exact_provider_facts_without_command_fields() {
    let mut values = Vec::new();
    for kind in ["cargo", "shell"] {
        let mut wire = serde_json::to_value(native(kind)).expect("wire");
        wire["args"] = serde_json::json!({"program":"must-never-run", "environment":{"PRIVATE_VALUE":"never-exposed"}});
        values.push(serde_json::from_value(wire).expect("native association"));
    }
    let evidence = projected(values);
    assert_eq!(evidence.gaps, []);
    assert_eq!(evidence.runnables.len(), 2);
    assert_eq!(
        evidence.runnables[0].declaration.to_string(),
        "src/main.rs:1:4"
    );
    assert_eq!(evidence.runnables[0].origin, origin());
    let public = serde_json::to_string(&evidence.runnables).expect("public facts");
    assert!(
        !public.contains("args") && !public.contains("must-never-run") && !public.contains("PRIVATE_VALUE"),
        "{public}"
    );
}

#[test]
fn unassociated_actions_are_a_limit_and_do_not_classify_from_prose() {
    let mut value = native("unfamiliar-workspace-technology");
    value.label = "test a convincing label".to_owned();
    value.location = None;
    let evidence = projected(vec![value]);
    assert_eq!(evidence.runnables, []);
    assert_eq!(evidence.gaps, []);
    assert_eq!(evidence.limits, [Limit::UnlocatedRunnablesNotLinked]);
}

#[test]
fn a_file_wide_test_group_does_not_bind_or_obscure_a_sibling_declaration() {
    let mut group = native("cargo");
    let location = group.location.as_mut().expect("location");
    location.target_range = LspRange::new(Position::new(0, 0), Position::new(2, 0));
    location.target_selection_range = location.target_range;
    let evidence = projected(vec![group]);
    assert_eq!(evidence.runnables, []);
    assert_eq!(evidence.gaps, []);
    assert_eq!(evidence.limits, [Limit::UnlocatedRunnablesNotLinked]);
}

#[test]
fn foreign_unplaceable_and_unknown_associated_claims_remain_gaps() {
    let unknown = native("unfamiliar-associated-technology");
    let mut foreign = native("cargo");
    foreign.location.as_mut().expect("location").target_uri =
        crate::provider::uri::uri_of(Path::new("/outside/src/main.rs")).expect("foreign URI");
    let mut misplaced = native("cargo");
    misplaced
        .location
        .as_mut()
        .expect("location")
        .target_selection_range = LspRange::new(Position::new(0, 0), Position::new(0, 2));
    let mut invalid_extent = native("cargo");
    invalid_extent
        .location
        .as_mut()
        .expect("location")
        .target_range
        .end = Position::new(99, 0);
    for value in [unknown, foreign, misplaced, invalid_extent] {
        let evidence = projected(vec![value]);
        assert_eq!(evidence.runnables, []);
        assert_eq!(evidence.gaps.len() + evidence.unplaced.len(), 1);
    }
}

#[test]
fn selection_and_extent_use_utf16_then_exact_source_declaration_bytes() {
    let source = "fn 𐐀() {}\n";
    let mut value = native("cargo");
    let location = value.location.as_mut().expect("location");
    location.target_range.end = Position::new(0, 10);
    location.target_selection_range.end = Position::new(0, 5);
    let evidence = project(
        Path::new("/workspace"),
        &file(),
        source,
        &[Declaration { name: 3..7, extent: 0..12 }],
        &origin(),
        vec![value],
    );
    assert_eq!(evidence.gaps, []);
    assert_eq!(evidence.runnables.len(), 1);
    assert_eq!(evidence.runnables[0].declaration.start().column.get(), 4);
    assert_eq!(evidence.runnables[0].declaration.end().column.get(), 5);
}

#[test]
fn one_document_answer_selects_each_runnable_without_leaking_to_siblings() {
    let mut helper = native("shell");
    let location = helper.location.as_mut().expect("location");
    location.target_range = LspRange::new(Position::new(1, 0), Position::new(1, 14));
    location.target_selection_range = LspRange::new(Position::new(1, 3), Position::new(1, 9));
    let mut workspace = native("cargo");
    workspace.location = None;
    let all = projected(vec![helper, workspace, native("cargo")]);
    assert_eq!(all.runnables.len(), 2);
    for (start, end, kind) in [(3, 7, RunnableKind::Cargo), (16, 22, RunnableKind::Shell)] {
        let at = crate::workspace::occurrence_at(SOURCE, start, end).expect("declaration");
        let selected = all
            .selected(&file(), &[at])
            .unwrap_or_else(|_| panic!("selection"));
        assert_eq!(selected.runnables.len(), 1);
        assert_eq!(selected.runnables[0].kind, kind);
        assert_eq!(selected.limits, [Limit::UnlocatedRunnablesNotLinked]);
        assert_eq!(selected.gaps, []);
    }
}

#[test]
fn a_located_problem_of_another_declaration_does_not_pollute_the_target() {
    let mut other = native("unknown-associated-kind");
    let location = other.location.as_mut().expect("location");
    location.target_range = LspRange::new(Position::new(1, 0), Position::new(1, 14));
    location.target_selection_range = LspRange::new(Position::new(1, 3), Position::new(1, 9));
    let main = crate::workspace::occurrence_at(SOURCE, 3, 7).expect("main declaration");
    let evidence = projected(vec![native("cargo"), other])
        .selected(&file(), &[main])
        .unwrap_or_else(|_| panic!("selected current declaration"));
    assert_eq!(evidence.runnables.len(), 1);
    assert_eq!(evidence.gaps, []);
}

#[test]
fn a_doctest_needs_one_exact_outline_extent_to_bind_its_name() {
    let source = "/// Example
fn demo() {}
";
    let mut value = native("cargo");
    let location = value.location.as_mut().expect("location");
    location.target_range.end = Position::new(1, 12);
    location.target_selection_range = location.target_range;
    let inspect = |declarations: &[Declaration]| {
        project(
            Path::new("/workspace"),
            &file(),
            source,
            declarations,
            &origin(),
            vec![value.clone()],
        )
    };
    let exact = || Declaration { name: 15..19, extent: 0..24 };
    let evidence = inspect(&[exact()]);
    assert_eq!(evidence.gaps, []);
    assert_eq!(evidence.runnables.len(), 1);
    assert_eq!(
        evidence.runnables[0].declaration.to_string(),
        "src/main.rs:2:4"
    );
    let partial = Declaration { name: 15..19, extent: 12..24 };
    for rejected in [inspect(&[partial]), inspect(&[exact(), exact()])] {
        assert_eq!(rejected.runnables, []);
        assert_eq!(rejected.gaps.len() + rejected.unplaced.len(), 1);
    }
}

#[test]
fn generated_test_selection_only_obscures_declarations_inside_its_expansion() {
    let mut generated = native("cargo");
    let location = generated.location.as_mut().expect("generated test");
    location.target_selection_range = LspRange::new(Position::new(0, 0), Position::new(0, 2));
    let all = projected(vec![generated]);
    let select = |start, end| {
        let at = crate::workspace::occurrence_at(SOURCE, start, end).expect("declaration");
        all.selected(&file(), &[at])
            .unwrap_or_else(|_| panic!("declaration"))
    };
    assert_eq!(select(3, 7).gaps.len(), 1);
    assert_eq!(select(16, 22).gaps, []);
}
