use code_contract::{EvidenceSource, Gap};

use super::*;

#[test]
fn without_a_report_only_a_verdict_that_nothing_refers_to_is_incomplete() {
    let native = provider("tsrs");
    let gap = Gap::EvidenceSourceUnavailable {
        source: EvidenceSource::ConventionSource,
        program: "fallow 3.40.0".to_owned(),
        install: "`./code-belt-setup fallow` in the folder of the binary release, or in the Code Belt source `cargo run --locked -p ait-release --example code-belt-setup -- fallow`".to_owned(),
    };
    let unavailable = Second::Unavailable(vec![gap.clone()]);
    let file = path("src/a.ts");
    let verdict =
        |unused| Verdict { file: &file, name: "f", line: "export const f = 1;", at: Vec::new(), native: &native, unused };
    assert_eq!(
        unavailable.qualify(&verdict(Some(true))),
        Qualification { gaps: vec![gap], limits: Vec::new() }
    );
    assert_eq!(
        unavailable.qualify(&verdict(Some(false))),
        Qualification::default()
    );
}

#[test]
fn a_file_of_another_language_has_no_second_verdict_even_when_fallow_gave_none() {
    let native = provider("rust-analyzer");
    let verdict = Verdict {
        file: &path("src/lib.rs"),
        name: "f",
        line: "pub fn f() {}",
        at: Vec::new(),
        native: &native,
        unused: Some(true),
    };
    let gap = Gap::EvidenceSourceUnavailable {
        source: EvidenceSource::ConventionSource,
        program: "fallow 3.40.0".to_owned(),
        install: "`./code-belt-setup fallow` in the folder of the binary release, or in the Code Belt source `cargo run --locked -p ait-release --example code-belt-setup -- fallow`".to_owned(),
    };
    let unavailable = Second::Unavailable(vec![gap]);
    assert_eq!(unavailable.qualify(&verdict), Qualification::default());
}

#[test]
fn a_typescript_declaration_without_fallow_report_has_its_gaps() {
    let native = provider("tsrs");
    let verdict = Verdict {
        file: &path("src/a.ts"),
        name: "f",
        line: "export const f = 1;",
        at: Vec::new(),
        native: &native,
        unused: Some(true),
    };
    let gap = Gap::EvidenceSourceUnavailable {
        source: EvidenceSource::ConventionSource,
        program: "node_modules".to_owned(),
        install: "npm install".to_owned(),
    };
    let unavailable = Second::Unavailable(vec![gap.clone()]);
    assert_eq!(unavailable.qualify(&verdict).gaps, vec![gap]);
}
