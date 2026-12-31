//! Tests of the text of an outcome: the answers that each rule prints, and the outcomes without one.

use std::num::NonZeroU32;

use ait_core::Outcome;
use code_contract::{
    CodeSymbol, Declaration, FileRole, Gap, Limit, LineText, OtherOccurrence, Position, Provider, Reference, Refs, RefsAnswer,
    RefsSymbolOutcome, Refusal, Selector, Span, SymbolName, Usage, Verdict, WorkspacePath,
};

use super::{Asked, can_delete, refs};

fn file(path: &str) -> WorkspacePath {
    WorkspacePath::parse(path).expect("a path inside the workspace")
}

fn name(text: &str) -> SymbolName {
    SymbolName::new(text.split('.').map(str::to_owned).collect()).expect("a name")
}

fn number(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).expect("a number from 1")
}

fn position(line: u32, column: u32) -> Position {
    serde_json::from_value(serde_json::json!({"line": line, "column": column}))
        .expect("a position with a positive line and column")
}

fn span(path: &str, line: u32, columns: std::ops::Range<u32>) -> Span {
    Span::new(
        file(path),
        position(line, columns.start),
        position(line, columns.end),
    )
    .expect("a span that holds a character")
}

fn text_of(line: &str) -> LineText {
    LineText::new(line.to_owned()).expect("the text of one line")
}

fn request(target: &str, line: Option<u32>) -> Refs {
    let (path, symbol) = target.split_once('#').expect("path#Name");
    Refs {
        expect: None,
        target: Selector::Symbol { file: file(path), name: name(symbol), line: line.map(number) },
        usage: None,
        depth: None,
    }
}

fn answer(declared: (&str, Span, &str), references: Vec<Reference>, mut others: Vec<OtherOccurrence>) -> RefsAnswer {
    let (symbol, declared_at, declared_text) = declared;
    others.push(OtherOccurrence {
        span: declared_at.clone(),
        verdict: Verdict::Declaration {},
        line_text: text_of(declared_text),
    });
    RefsAnswer {
        unfiltered_dependency: None,
        symbol: CodeSymbol::new(
            name(symbol),
            vec![Declaration { span: declared_at.clone(), line_text: text_of(declared_text) }],
        )
        .expect("a symbol with a declaration"),
        next: code_contract::Next::source(
            declared_at.file(),
            &name(symbol),
            Some(declared_at.start().line),
        ),
        shown: Vec::new(),
        take_care: Vec::new(),
        implementations: Vec::new(),
        framework_uses: Vec::new(),
        compiler_registrations: Vec::new(),
        runnables: Vec::new(),
        chain: None,
        references,
        others,
        limits: vec![
            Limit::ComputedPropertyName,
            Limit::NameBuiltFromStrings,
            Limit::ConsumerOutsideTheWorkspace,
            Limit::OtherLanguage,
            Limit::FileIgnoredByGit,
        ],
        snapshot: "9f2c".to_owned(),
        provider: Provider { name: "tsrs".to_owned(), version: "7.1.0-beta".to_owned() },
    }
}

const END: &str = "\
limits: computed property names · names built from strings · consumers outside this workspace · other languages · files ignored by Git that the provider does not name
provider: tsrs 7.1.0-beta";

fn complete_deletion_text(target: &str, value: RefsAnswer) -> String {
    let request = request(target, None);
    let asked = Asked { workspace: std::path::Path::new("/workspace"), request: &request };
    can_delete(&asked, &Outcome::settle(value, 1, vec![]))
}

#[test]
fn a_common_name_keeps_every_position_and_related_declaration_but_sheds_unrelated_source() {
    let mut others: Vec<_> = (1..=32)
        .map(|line| OtherOccurrence {
            span: span("a.ts", line, 4..8),
            verdict: Verdict::NotCode {},
            line_text: text_of("// size of another object"),
        })
        .collect();
    others.push(OtherOccurrence {
        span: span("b.ts", 1, 1..5),
        verdict: Verdict::RelatedDeclaration {},
        line_text: text_of("size(): number"),
    });
    let request = request("c.ts#size", None);
    let asked = Asked { workspace: std::path::Path::new("/workspace"), request: &request };
    let value = answer(("size", span("c.ts", 1, 1..5), "size() {}"), vec![], others);
    let text = refs(&asked, &Outcome::settle(value, 34, vec![]));
    let places: Vec<_> = (1..=32).map(|line| format!("{line}:4")).collect();
    let listed = format!("  a.ts  not code {}\n", places.join(", "));
    assert!(text.contains(&listed), "{text}");
    assert!(text.contains("size(): number"));
    assert!(text.contains("size() {}"));
    assert!(text.contains("--json"));
    assert!(!text.contains("another object"));
}

#[test]
fn native_runnable_protects_a_declaration_without_inventing_a_reference() {
    use code_contract::{EvidenceSource, Origin, Runnable, RunnableKind};
    let declared = span("src/main.rs", 1, 4..8);
    let mut value = answer(("main", declared.clone(), "fn main() {}"), vec![], vec![]);
    value.runnables.push(Runnable {
        declaration: declared,
        label: text_of("run fixture"),
        kind: RunnableKind::Cargo,
        origin: Origin {
            source: EvidenceSource::LanguageProvider,
            program: Provider { name: "rust-analyzer".to_owned(), version: "test".to_owned() },
        },
    });
    let text = complete_deletion_text("src/main.rs#main", value);
    assert!(
        text.starts_with("no: 1 runnable reported for main\n"),
        "{text}"
    );
    assert!(
        text.contains("runnable: run fixture at src/main.rs:1:4"),
        "{text}"
    );
    assert!(text.contains("0 references"), "{text}");
}

#[test]
fn implementations_alone_report_the_list_that_prevents_deletion() {
    let mut value = answer(
        ("build", span("src/lib.rs", 1, 4..9), "fn build();"),
        vec![],
        vec![],
    );
    value
        .implementations
        .push(Declaration { span: span("src/impl.rs", 3, 4..9), line_text: text_of("fn build() {}") });
    let text = complete_deletion_text("src/lib.rs#build", value);
    assert!(
        text.starts_with("no: no reference to build, and 1 implementation tied to it\n"),
        "{text}"
    );
}

#[test]
fn compiler_registration_is_shown_as_registration_and_vetoes_deletion() {
    use code_contract::{CompilerRegistration, CompilerRegistrationKind, EvidenceSource, Origin};
    let declared = span("src/main.rs", 2, 8..13);
    let mut value = answer(("ALLOC", declared.clone(), "static ALLOC"), vec![], vec![]);
    value.compiler_registrations.push(CompilerRegistration {
        kind: CompilerRegistrationKind::GlobalAllocator,
        declaration: declared,
        attribute: span("src/main.rs", 1, 1..20),
        conditional: false,
        origin: Origin {
            source: EvidenceSource::Syntax,
            program: Provider { name: "ra_ap_syntax".to_owned(), version: "0.0.374".to_owned() },
        },
    });
    let text = complete_deletion_text("src/main.rs#ALLOC", value);
    assert!(
        text.starts_with("no: 1 compiler registration declared for ALLOC\n"),
        "{text}"
    );
    assert!(
        text.contains("compiler registration: global_allocator at src/main.rs:1:1 for src/main.rs:2:8"),
        "{text}"
    );
    assert!(text.contains("activation unresolved"), "{text}");
}

/// An answer with three references, three other occurrences and two gaps. The files and the
/// lines are invented.
fn with_gaps() -> RefsSymbolOutcome {
    let import = "import { makeStore as build } from './store';";
    let reference = |line, columns, alias: Option<&str>, usage, text| Reference {
        span: span("src/main.ts", line, columns),
        alias: alias.map(str::to_owned),
        line_text: text_of(text),
        role: FileRole::Product,
        usage,
        holder: None,
    };
    Outcome::settle(
        answer(
            (
                "makeStore",
                span("src/store.ts", 3, 17..26),
                "export function makeStore(): Store {",
            ),
            vec![
                reference(1, 10..19, None, Usage::ImportUnderAnotherName, import),
                reference(1, 23..28, Some("build"), Usage::AliasBinding, import),
                reference(
                    4,
                    15..20,
                    Some("build"),
                    Usage::Call,
                    "const store = build();",
                ),
            ],
            vec![
                OtherOccurrence {
                    span: span("src/main.ts", 7, 5..14),
                    verdict: Verdict::OtherSymbol { declared_at: Some(span("src/main.ts", 7, 5..14)) },
                    line_text: text_of("    makeStore: 1,"),
                },
                OtherOccurrence {
                    span: span("src/store.ts", 1, 4..13),
                    verdict: Verdict::NotCode {},
                    line_text: text_of("// makeStore builds the store."),
                },
            ],
        ),
        8,
        vec![
            Gap::UnreadableFolder { folder: file("src/locked"), reason: "Permission denied (os error 13)".to_owned() },
            Gap::NoVerdict {
                missing_target: None,
                file: file("src/user.ts"),
                at: vec![position(4, 1), position(9, 3)],
                reason: "the provider gave no definition for this identifier".to_owned(),
            },
        ],
    )
}

#[path = "tests/outcomes.rs"]
mod outcomes;

#[test]
fn session_stop_text_preserves_the_settled_and_unsettled_rows() {
    use code_contract::{SessionGap, SessionSettlement, SessionStopAnswer, StoppedSession};

    let reaped = StoppedSession { workspace: "/first".to_owned(), settlement: SessionSettlement::Reaped {} };
    let answered = Outcome::settle(
        SessionStopAnswer { sessions: vec![reaped.clone()] },
        1,
        Vec::new(),
    );
    assert_eq!(
        super::session_stop(&answered),
        "answered: 1 kept servers ended\n  /first: reaped\n"
    );

    let reason = "a question still used the session".to_owned();
    let incomplete = Outcome::settle(
        SessionStopAnswer {
            sessions: vec![
                reaped,
                StoppedSession {
                    workspace: "/second".to_owned(),
                    settlement: SessionSettlement::Unsettled { reason: reason.clone() },
                },
            ],
        },
        2,
        vec![SessionGap::Unsettled { workspace: "/second".to_owned(), reason }],
    );
    assert_eq!(
        super::session_stop(&incomplete),
        "incomplete: 1 of 2 kept servers did not settle\n  /first: reaped\n  /second: not settled: a question still used the session\n"
    );
}

#[test]
fn wide_references_put_risks_first_and_preserve_locations_aliases_and_holders() {
    let mut uses: Vec<_> = (1..=32)
        .map(|n| Reference {
            span: span("test/a.ts", n, 3..8),
            alias: Some("build".into()),
            line_text: text_of("  build(); // repeated source"),
            role: FileRole::Test,
            usage: Usage::Call,
            holder: None,
        })
        .collect();
    uses[0].holder = Some(code_contract::Holder {
        name: name("suite"),
        kind: code_contract::SymbolKind::Function,
        lines: code_contract::Lines { first: number(1), last: number(1) },
    });
    uses[1].usage = Usage::AliasBinding;
    uses.push(Reference {
        span: span("lib.ts", 9, 1..5),
        alias: None,
        line_text: text_of("make(); // only product call"),
        role: FileRole::Product,
        usage: Usage::Call,
        holder: None,
    });
    let value = answer(
        ("make", span("c.ts", 1, 1..5), "function make() {}"),
        uses,
        vec![],
    );
    let gap = Gap::UnreadableFolder { folder: file("locked"), reason: "denied".into() };
    let request = request("c.ts#make", None);
    let asked = Asked { workspace: std::path::Path::new("/workspace"), request: &request };
    let text = refs(&asked, &Outcome::settle(value, 35, vec![gap]));
    assert!(text.starts_with("incomplete: 33 references"), "{text}");
    assert!(
        text.split_once("references in product")
            .expect("product references")
            .0
            .contains("denied")
    );
    assert_eq!(text.matches("denied").count(), 1);
    assert!(text.contains("only product call"));
    assert!(text.contains("--json"));
    assert!(text.contains("suite[1-1]"));
    assert!(text.contains("1:3  call through build"));
    assert!(text.contains("2:3  alias binding: build"));
    for n in 3..=32 {
        assert!(
            text.contains(&format!("{n}:3  call through build")),
            "{text}"
        );
    }
    assert!(!text.contains("repeated source"));
}
