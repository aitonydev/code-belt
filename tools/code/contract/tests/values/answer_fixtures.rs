use super::fixtures::{declaration_of_greet, references_to_greet, shown_greet};
use super::support::{at, line, name, number, path, span};
use code_contract::{CodeSymbol, Consideration, Gap, Limit, OtherOccurrence, Provider, RefsAnswer, Verdict};
use serde_json::Value;

pub(super) fn answer() -> RefsAnswer {
    RefsAnswer {
        unfiltered_dependency: None,
        symbol: CodeSymbol::new(name(&["greet"]), vec![declaration_of_greet()]).expect("a symbol"),
        shown: vec![shown_greet()],
        next: code_contract::Next::source(
            &path("packages/core/src/named.ts"),
            &name(&["greet"]),
            Some(number(2)),
        ),
        references: references_to_greet(),
        implementations: Vec::new(),
        framework_uses: Vec::new(),
        compiler_registrations: Vec::new(),
        runnables: Vec::new(),
        chain: None,
        take_care: vec![Consideration::Alias { name: "hello".to_owned(), at: span("packages/app/src/use-alias.ts", 3, 24, 5) }],
        others: vec![
            OtherOccurrence {
                span: span("packages/app/src/other-greet.ts", 2, 10, 5),
                verdict: Verdict::OtherSymbol { declared_at: Some(span("packages/app/src/other-greet.ts", 2, 10, 5)) },
                line_text: line("function greet(): number {"),
            },
            OtherOccurrence {
                span: span("packages/app/src/polite.ts", 4, 3, 5),
                verdict: Verdict::RelatedDeclaration {},
                line_text: line("  greet(name: string): string {"),
            },
            OtherOccurrence {
                span: span("packages/core/src/named.ts", 1, 4, 5),
                verdict: Verdict::NotCode {},
                line_text: line("// greet says hello"),
            },
            OtherOccurrence {
                span: span("packages/core/src/named.ts", 2, 17, 5),
                verdict: Verdict::Declaration {},
                line_text: line("export function greet(name: string): string {"),
            },
        ],
        limits: vec![
            Limit::ComputedPropertyName,
            Limit::NameBuiltFromStrings,
            Limit::ConsumerOutsideTheWorkspace,
            Limit::OtherLanguage,
            Limit::FileIgnoredByGit,
        ],
        snapshot: "0a1b2c3d".to_owned(),
        provider: Provider { name: "tsrs".to_owned(), version: "7.1.0-beta".to_owned() },
    }
}

pub(super) fn answer_on_the_wire() -> Value {
    serde_json::from_str(include_str!("../../../tests/fixtures/answer-wire.json")).unwrap()
}

pub(super) fn gaps() -> Vec<Gap> {
    vec![
        Gap::UnreadableFile { file: path("packages/app/src/locked.ts"), reason: "Permission denied (os error 13)".to_owned() },
        Gap::UnreadableFolder { folder: path("packages/app/src/locked"), reason: "Permission denied (os error 13)".to_owned() },
        Gap::NoVerdict {
            missing_target: None,
            file: path("scripts/seed.ts"),
            at: vec![at(1, 10), at(4, 32)],
            reason: "the request timed out".to_owned(),
        },
        Gap::MethodsDisagree { file: path("packages/app/src/use-lazy.ts"), at: vec![at(3, 11)] },
        Gap::ProviderNotReady {
            file: path("src/lib.rs"),
            at: vec![at(8, 5)],
            reason: "rust-analyzer had not finished loading the workspace after 300000 ms".to_owned(),
        },
    ]
}
