use std::path::Path;

use code_contract::{FileTarget, Gap, Refusal, Selector, WorkspacePath};

use super::catalog::Catalog;
use crate::syntax::formats::Format;

#[test]
fn a_missing_target_snapshot_refuses_new_files_before_it_is_returned() {
    for (selected, source, added, repair) in [
        ("doc.md", "[guide](guide.md)\n", "guide.md", "# Guide\n"),
        (
            "query.sql",
            "-- dialect: postgresql\nSELECT 1 FROM people;\n",
            "schema.sql",
            "-- dialect: postgresql\nCREATE TABLE people (id int);\n",
        ),
    ] {
        let root = tempfile::tempdir().expect("the workspace");
        std::fs::write(root.path().join(selected), source).expect("a referencing file");
        let file = WorkspacePath::parse(selected).expect("selected file");
        let mut catalog = Catalog::new(root.path());
        catalog.parse_file(&file, Format::of(Path::new(selected)).expect("a format"));
        assert!(catalog.read_outgoing(&file, None, &|| false).is_ok());
        let (_, gaps) = catalog.outgoing(&file, None);
        assert!(
            matches!(
                gaps.as_slice(),
                [Gap::NoVerdict { missing_target: Some(_), .. }]
            ),
            "{gaps:?}"
        );
        catalog.gaps.extend(gaps);
        catalog.snapshot().expect("stable absence");
        std::fs::write(root.path().join(added), repair).expect("a concurrent repair");
        assert_eq!(
            catalog.snapshot(),
            Err(Refusal::SnapshotChanged { file: WorkspacePath::parse(added).expect("added file") })
        );
    }
}

// rustix creates no FIFO on Apple targets.
#[cfg(not(target_vendor = "apple"))]
#[test]
fn a_fifo_schema_is_an_unreadable_source_and_cannot_prove_table_absence() {
    let root = tempfile::tempdir().expect("the workspace");
    let file = WorkspacePath::parse("query.sql").expect("selected file");
    std::fs::write(
        root.path().join(file.as_str()),
        "-- dialect: postgresql\nSELECT 1 FROM people;\n",
    )
    .expect("the query");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        root.path().join("schema.sql"),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR,
        0,
    )
    .expect("a FIFO schema");
    let mut catalog = Catalog::new(root.path());
    catalog.parse_file(&file, Format::of(Path::new(file.as_str())).expect("SQL"));
    assert!(catalog.read_outgoing(&file, None, &|| false).is_ok());
    assert!(matches!(catalog.gaps.as_slice(), [Gap::UnreadableFile { file, .. }] if file.as_str() == "schema.sql"));
    let (edges, gaps) = catalog.outgoing(&file, None);
    assert_eq!(edges, Vec::new());
    assert!(matches!(
        gaps.as_slice(),
        [Gap::NoVerdict { missing_target: None, .. }]
    ));
}

#[test]
fn a_selected_missing_anchor_checks_the_document_again_before_refusal() {
    let root = tempfile::tempdir().expect("the workspace");
    let file = WorkspacePath::parse("guide.md").expect("selected file");
    let path = root.path().join(file.as_str());
    std::fs::write(&path, "# Introduction\n").expect("no setup anchor yet");
    let selector = Selector::Anchor { file: file.clone(), anchor: "setup".to_owned() };
    let mut catalog = Catalog::new(root.path());
    catalog.parse_file(&file, Format::MARKDOWN);
    assert_eq!(
        catalog.select(&file, &selector),
        Err(Refusal::FormatTargetMissing { target: FileTarget::Anchor { file: file.clone(), anchor: "setup".to_owned() } })
    );
    std::fs::write(path, "# Setup\n").expect("a concurrent anchor repair");
    assert_eq!(
        catalog.select(&file, &selector),
        Err(Refusal::SnapshotChanged { file: file.clone() })
    );
}

fn deletion_of(root: &Path, direction: super::Direction) -> code_contract::FileOutcome {
    let file = WorkspacePath::parse("db/001.sql").expect("the migration");
    let selector = Selector::Symbol {
        file: file.clone(),
        name: code_contract::SymbolName::new(vec!["teams".to_owned()]).expect("a name"),
        line: None,
    };
    let format = Format::of(Path::new(file.as_str())).expect("SQL");
    let Ok(outcome) = super::answer(root, (&file, format), &selector, direction, &|| false) else {
        panic!("the question ends in an answer");
    };
    outcome
}

fn workspace_with_a_table(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("the workspace");
    std::fs::create_dir(root.path().join("db")).expect("a folder");
    std::fs::write(
        root.path().join("db/001.sql"),
        "-- dialect: postgresql\nCREATE TABLE teams (id int);\n",
    )
    .expect("the migration");
    for (path, text) in files {
        std::fs::write(root.path().join(path), text).expect("an application file");
    }
    root
}

/// The files that name the table `teams`, as the files of a deletion answer: the gaps' files, and the
/// files of its references.
fn named_files(outcome: &code_contract::FileOutcome) -> (Vec<String>, Vec<String>) {
    let (value, gaps) = match outcome {
        code_contract::FileOutcome::Answered { value, .. } => (value, Vec::new()),
        code_contract::FileOutcome::Incomplete { value, coverage } => (value, coverage.gaps().to_vec()),
        other => panic!("{other:?}"),
    };
    let mut files: Vec<_> = gaps
        .iter()
        .map(|gap| match gap {
            Gap::NoVerdict { file, .. } => file.as_str().to_owned(),
            other => panic!("{other:?}"),
        })
        .collect();
    files.sort();
    let mut references: Vec<_> = value
        .format_references
        .iter()
        .map(|reference| {
            serde_json::to_value(&reference.from).expect("a span")["file"]
                .as_str()
                .expect("a file")
                .to_owned()
        })
        .collect();
    references.sort();
    (references, files)
}

#[test]
fn a_table_call_of_an_orm_is_a_reference_of_the_table_and_a_query_string_is_a_gap() {
    let root = workspace_with_a_table(&[
        (
            "schema.ts",
            "export const teams = pgTable(\"teams\", {});\n",
        ),
        (
            "other.ts",
            "const teams = [];\nconst teamsCount = teams.length;\n",
        ),
        (
            "repo.ts",
            "export const q = db.execute(\"select * from teams\");\n",
        ),
    ]);
    for direction in [super::Direction::Deleting, super::Direction::Incoming] {
        let (references, gaps) = named_files(&deletion_of(root.path(), direction));
        assert_eq!(references, ["schema.ts"]);
        assert_eq!(
            gaps,
            ["repo.ts"],
            "the ORM call is no gap beside its own reference"
        );
    }
}

#[test]
fn the_references_of_a_table_gap_the_string_that_names_it_as_its_deletion_does() {
    let root = workspace_with_a_table(&[("repo.ts", "export const q = sql`select * from teams`;\n")]);
    let (references, gaps) = named_files(&deletion_of(root.path(), super::Direction::Incoming));
    assert_eq!(
        (references, gaps),
        (Vec::<String>::new(), vec!["repo.ts".to_owned()])
    );
}

#[test]
fn a_table_that_nothing_names_has_no_application_gap_and_another_language_and_a_column_are_candidates() {
    let root = workspace_with_a_table(&[("other.ts", "const teams = [];\n")]);
    assert!(matches!(
        deletion_of(root.path(), super::Direction::Deleting),
        code_contract::FileOutcome::Answered { .. }
    ));
    std::fs::write(
        root.path().join("repo.py"),
        "cur.execute('select * from teams')\n",
    )
    .expect("Python");
    std::fs::write(root.path().join("schema.yml"), "tables:\n  - teams\n").expect("a configuration");
    let (references, gaps) = named_files(&deletion_of(root.path(), super::Direction::Deleting));
    assert_eq!(
        (references, gaps),
        (
            Vec::<String>::new(),
            vec!["repo.py".to_owned(), "schema.yml".to_owned()]
        )
    );
}

#[test]
fn a_prisma_model_is_a_reference_of_its_table_at_its_map_and_a_mapped_model_is_not_the_table_of_its_name() {
    let root = workspace_with_a_table(&[(
        "schema.prisma",
        "model Team {\n  id Int\n  @@map(\"teams\")\n}\nmodel teams {\n  id Int\n  @@map(\"other\")\n}\n",
    )]);
    let outcome = deletion_of(root.path(), super::Direction::Deleting);
    let (references, _) = named_files(&outcome);
    assert_eq!(
        references,
        ["schema.prisma"],
        "only the model mapped to teams"
    );
    let code_contract::FileOutcome::Incomplete { value, .. } = outcome else {
        panic!("the lines that name the model are gaps");
    };
    let [reference] = value.format_references.as_slice() else {
        panic!("{:?}", value.format_references);
    };
    let from = serde_json::to_value(&reference.from).expect("a span");
    assert_eq!(
        (
            from["start"]["line"].as_u64(),
            from["start"]["column"].as_u64()
        ),
        (Some(3), Some(9))
    );
    assert_eq!(reference.origin.program.name, "code-belt");
}
