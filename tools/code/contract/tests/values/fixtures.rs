use super::support::{line, name, path, span};
use code_contract::{Declaration, FileRole, Holder, Lines, Reference, Refs, Selector, ShownDeclaration, SymbolKind, Usage};
use std::num::NonZeroU32;

/// The declaration of `greet` as `show` gives it: an exported function on lines 2 to 4.
pub(super) fn shown_greet() -> ShownDeclaration {
    ShownDeclaration {
        span: span("packages/core/src/named.ts", 2, 17, 5),
        kind: SymbolKind::Function,
        exported: true,
        signature: line("export function greet(name: string): string"),
        detail: None,
        lines: Lines { first: NonZeroU32::new(2).expect("a line"), last: NonZeroU32::new(4).expect("a line") },
        sources: None,
        tags: Vec::new(),
    }
}

pub(super) fn declaration_of_greet() -> Declaration {
    Declaration {
        span: span("packages/core/src/named.ts", 2, 17, 5),
        line_text: line("export function greet(name: string): string {"),
    }
}

pub(super) fn request() -> Refs {
    Refs {
        expect: None,
        target: Selector::Symbol { file: path("packages/core/src/named.ts"), name: name(&["greet"]), line: None },
        usage: None,
        depth: None,
    }
}

/// Two references in `use-alias.ts`: the name in its import under another name, and a call
/// through the alias at the top level of the file, held by the constant `greeting` of line 3.
pub(super) fn references_to_greet() -> Vec<Reference> {
    vec![
        Reference {
            span: span("packages/app/src/use-alias.ts", 1, 10, 5),
            alias: None,
            line_text: line("import { greet as hello } from '@fix/core';"),
            role: FileRole::Product,
            usage: Usage::ImportUnderAnotherName,
            holder: None,
        },
        Reference {
            span: span("packages/app/src/use-alias.ts", 3, 24, 5),
            alias: Some("hello".to_owned()),
            line_text: line("export const greeting = hello('you');"),
            role: FileRole::Product,
            usage: Usage::Call,
            holder: Some(Holder {
                name: name(&["greeting"]),
                kind: SymbolKind::Variable,
                lines: Lines { first: NonZeroU32::new(3).expect("a line"), last: NonZeroU32::new(3).expect("a line") },
            }),
        },
    ]
}
