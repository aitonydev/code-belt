use super::support::{assert_wire, at, path};
use code_contract::{
    DescribeAnswer, EvidenceAvailability, EvidenceSource, FrameworkUse, Gap, LanguageEvidence, LanguageName, Limit, Origin,
    Provider, SourceAvailability,
};
use serde_json::json;

fn oxc() -> Origin {
    Origin { source: EvidenceSource::ExactSyntax, program: Provider { name: "oxc".to_owned(), version: "0.165.1".to_owned() } }
}

#[test]
fn origins_and_new_gaps_keep_their_evidence_on_the_wire() {
    let oxc_wire = json!({"source":"exact_syntax","program":{"name":"oxc","version":"0.165.1"}});
    assert_wire(&oxc(), oxc_wire.clone());
    let graph = Origin {
        source: EvidenceSource::ModuleGraph,
        program: Provider { name: "resolver".to_owned(), version: "2.0".to_owned() },
    };
    let file = path("src/main.ts");
    let positions = vec![at(1, 19)];
    let cases = [
        (
            Gap::SourcesDisagree { file: file.clone(), at: positions.clone(), first: Box::new(oxc()), second: Box::new(graph) },
            json!({"kind":"sources_disagree","file":"src/main.ts","at":[{"line":1,"column":19}],
                "first":oxc_wire,"second":{"source":"module_graph","program":{"name":"resolver","version":"2.0"}}}),
        ),
        (
            Gap::UnparsedFile { file: file.clone(), origin: oxc() },
            json!({"kind":"unparsed_file","file":"src/main.ts","origin":oxc_wire}),
        ),
        (
            Gap::EvidenceSourceUnavailable {
                source: EvidenceSource::ConventionSource,
                program: "fallow".to_owned(),
                install: "code-belt-setup fallow".to_owned(),
            },
            json!({"kind":"evidence_source_unavailable","source":"convention_source",
            "program":"fallow","install":"code-belt-setup fallow"}),
        ),
        (
            Gap::UnresolvedImport { file, at: positions, specifier: "./none".to_owned() },
            json!({"kind":"unresolved_import","file":"src/main.ts","at":[{"line":1,"column":19}],"specifier":"./none"}),
        ),
    ];
    for (gap, wire) in cases {
        assert_wire(&gap, wire);
    }
}

#[test]
fn a_public_package_export_gap_names_its_file_and_the_export_of_its_package() {
    assert_wire(
        &Gap::PublicPackageExport {
            file: path("src/main.ts"),
            at: vec![at(1, 19)],
            package: "@fix/core".to_owned(),
            export: "./*".to_owned(),
        },
        json!({"kind":"public_package_export","file":"src/main.ts","at":[{"line":1,"column":19}],
            "package":"@fix/core","export":"./*"}),
    );
}

#[test]
fn each_new_limit_names_what_the_answer_does_not_cover() {
    for (limit, wire) in [
        (Limit::DynamicDispatch, "dynamic_dispatch"),
        (Limit::StringKeyedRegistry, "string_keyed_registry"),
        (Limit::InjectionByToken, "injection_by_token"),
        (Limit::MacroBody, "macro_body"),
        (
            Limit::EmbeddedLanguageWithoutProvider,
            "embedded_language_without_provider",
        ),
        (
            Limit::FrameworkExportsNotListed,
            "framework_exports_not_listed",
        ),
    ] {
        assert_wire(&limit, json!(wire));
    }
}

#[test]
fn a_retained_entry_limit_names_its_file_and_the_source_that_keeps_it() {
    assert_wire(
        &Limit::RetainedByEntry { file: "packages/app/src/main.ts".to_owned(), source: "default index".to_owned() },
        json!({"retained_by_entry": {"file": "packages/app/src/main.ts", "source": "default index"}}),
    );
}

#[test]
fn a_retained_limit_names_its_package_and_its_export_pattern() {
    assert_wire(
        &Limit::RetainedByPackageExports { package: "@fix/core".to_owned(), export: "./*".to_owned() },
        json!({"retained_by_package_exports": {"package": "@fix/core", "export": "./*"}}),
    );
}

#[test]
fn a_framework_use_names_its_framework_file_and_origin() {
    let found = FrameworkUse {
        framework: "expo-router".to_owned(),
        file: path("app/index.tsx"),
        origin: Origin {
            source: EvidenceSource::ConventionSource,
            program: Provider { name: "fallow".to_owned(), version: "3.40.0".to_owned() },
        },
    };
    assert_wire(
        &found,
        json!({
            "framework": "expo-router",
            "file": "app/index.tsx",
            "origin": {
                "source": "convention_source",
                "program": {"name": "fallow", "version": "3.40.0"}
            }
        }),
    );
}

#[test]
fn the_matrix_distinguishes_the_four_states_of_an_evidence_source() {
    let statuses = [
        (
            EvidenceSource::ExactSyntax,
            EvidenceAvailability::Available { program: oxc().program },
        ),
        (
            EvidenceSource::LanguageProvider,
            EvidenceAvailability::Missing { program: "tsrs".to_owned(), install: "mise use tsrs".to_owned() },
        ),
        (
            EvidenceSource::ModuleGraph,
            EvidenceAvailability::Unavailable {
                program: "resolver".to_owned(),
                reason: "version check failed".to_owned(),
                install: "install resolver".to_owned(),
            },
        ),
        (EvidenceSource::Index, EvidenceAvailability::Unsupported {}),
    ];
    let answer = DescribeAnswer {
        profiles: Vec::new(),
        matrix: vec![LanguageEvidence {
            language: LanguageName::TypeScript,
            sources: statuses
                .into_iter()
                .map(|(source, status)| SourceAvailability { source, status })
                .collect(),
        }],
    };
    assert_wire(
        &answer,
        json!({"matrix":[{"language":"typescript","sources":[
            {"source":"exact_syntax","status":{"kind":"available","program":{"name":"oxc","version":"0.165.1"}}},
            {"source":"language_provider","status":{"kind":"missing","program":"tsrs","install":"mise use tsrs"}},
            {"source":"module_graph","status":{"kind":"unavailable","program":"resolver","reason":"version check failed","install":"install resolver"}},
            {"source":"index","status":{"kind":"unsupported"}}
        ]}]}),
    );
}
