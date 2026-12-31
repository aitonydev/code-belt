//! What the tokens of a macro show about the items that its calls make, without expanding it.

use std::collections::BTreeSet;

use ra_ap_syntax::{AstNode, Edition, NodeOrToken, SourceFile, SyntaxKind, SyntaxToken};

use super::edition::adds_no_item;

/// The items that a macro, or one call of it, can make.
#[derive(Clone, Default)]
pub(crate) struct Items {
    pub(crate) tests: bool,
    pub(crate) names: BTreeSet<String>,
}

impl Items {
    pub(crate) fn with(mut self, other: &Self) -> Self {
        self.tests |= other.tests;
        self.names.extend(other.names.iter().cloned());
        self
    }
}

/// Reads the tokens of a macro definition or a macro call. A source file enters a crate only
/// through the token `mod`, an included file, or an attribute or another macro that writes one, so
/// a text without the first two whose attributes and macros are all known adds none. Nothing when
/// the tokens leave that open. `known` answers for a macro that the text calls by its name.
pub(crate) fn items(text: &str, known: &dyn Fn(&str) -> bool) -> Option<Items> {
    let tokens: Vec<SyntaxToken> = SourceFile::parse(text, Edition::CURRENT)
        .tree()
        .syntax()
        .descendants_with_tokens()
        .filter_map(NodeOrToken::into_token)
        .filter(|token| !token.kind().is_trivia())
        .collect();
    let mut found = Items::default();
    for at in 0..tokens.len() {
        let Some((before, [token, after @ ..])) = tokens.split_at_checked(at) else {
            break;
        };
        let settled = match token.kind() {
            SyntaxKind::MOD_KW => false,
            SyntaxKind::BANG => is_known_call(before, after, known),
            SyntaxKind::POUND => attribute(after, &mut found.tests),
            _ => true,
        };
        settled.then_some(())?;
        found.names.extend(declared(token, after.first()));
    }
    Some(found)
}

/// Whether a `!` calls no macro, or one that adds no source. A call stands between a name and an
/// opening delimiter, as in `name!(`.
fn is_known_call(before: &[SyntaxToken], after: &[SyntaxToken], known: &dyn Fn(&str) -> bool) -> bool {
    let opens = after
        .first()
        .is_some_and(|next| ["(", "[", "{"].contains(&next.text()));
    let named = before
        .last()
        .is_some_and(|name| name.kind() == SyntaxKind::IDENT);
    !(opens && named) || is_known(before, known)
}

/// Whether the macro that `before` ends with is one that adds no source: a macro of the standard
/// library, or a name that `known` answers for. A path must start at the standard library.
fn is_known(before: &[SyntaxToken], known: &dyn Fn(&str) -> bool) -> bool {
    let Some((name, path)) = before.split_last() else {
        return false;
    };
    // The two colons of a path stand apart in a macro body, and `key: name!(…)` has one.
    let is_colon = |token: &&SyntaxToken| token.text().starts_with(':');
    let colons: usize = path
        .iter()
        .rev()
        .take_while(is_colon)
        .map(|token| token.text().len())
        .sum();
    if colons == 2 {
        let owner = path.iter().rev().find(|token| !is_colon(token));
        return owner.is_some_and(|owner| STANDARD.contains(&owner.text())) && NO_SOURCE.contains(&name.text());
    }
    // `$name!(…)` calls whatever the caller wrote.
    path.last()
        .is_none_or(|last| last.kind() != SyntaxKind::DOLLAR)
        && known(name.text())
}

const STANDARD: [&str; 3] = ["std", "core", "alloc"];

/// Whether the attribute after a `#` adds no item, or only marks a test.
fn attribute(after: &[SyntaxToken], tests: &mut bool) -> bool {
    let after = match after {
        [bang, rest @ ..] if bang.kind() == SyntaxKind::BANG => rest,
        _ => after,
    };
    if after
        .first()
        .is_none_or(|token| token.kind() != SyntaxKind::L_BRACK)
    {
        // A `#` of a format string or of another grammar is no attribute.
        return true;
    }
    let mut depth = 0_usize;
    let end = after.iter().position(|token| {
        match token.kind() {
            SyntaxKind::L_BRACK => depth += 1,
            SyntaxKind::R_BRACK => depth -= 1,
            _ => {}
        }
        depth == 0
    });
    let Some(inside) = end.and_then(|end| after.get(1..end)) else {
        return false;
    };
    let text: String = inside
        .iter()
        .flat_map(|token| [token.text(), " "])
        .collect();
    let marks_a_test = matches!(
        inside.first().map(SyntaxToken::text),
        Some("test" | "ignore" | "should_panic")
    );
    *tests |= marks_a_test;
    marks_a_test || adds_no_item(&text)
}

/// The name after `keyword`, when that is the keyword of an item.
fn declared(keyword: &SyntaxToken, name: Option<&SyntaxToken>) -> Option<String> {
    let item = matches!(
        keyword.kind(),
        SyntaxKind::FN_KW
            | SyntaxKind::STRUCT_KW
            | SyntaxKind::ENUM_KW
            | SyntaxKind::TRAIT_KW
            | SyntaxKind::TYPE_KW
            | SyntaxKind::CONST_KW
            | SyntaxKind::STATIC_KW
    );
    name.filter(|name| item && name.kind() == SyntaxKind::IDENT)
        .map(|name| name.text().to_owned())
}

/// The macros of the standard library that read no source file of the crate.
pub(crate) const NO_SOURCE: [&str; 37] = [
    "assert",
    "assert_eq",
    "assert_ne",
    "cfg",
    "column",
    "compile_error",
    "concat",
    "const_format_args",
    "dbg",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "env",
    "eprint",
    "eprintln",
    "file",
    "format",
    "format_args",
    "is_x86_feature_detected",
    "line",
    "macro_rules",
    "matches",
    "module_path",
    "option_env",
    "panic",
    "print",
    "println",
    "ready",
    "stringify",
    "thread_local",
    "todo",
    "try",
    "unimplemented",
    "unreachable",
    "vec",
    "write",
    "writeln",
];

#[cfg(test)]
mod tests {
    use super::{NO_SOURCE, items};

    fn known(text: &str) -> Option<(bool, Vec<String>)> {
        items(text, &|name| NO_SOURCE.contains(&name)).map(|found| (found.tests, found.names.into_iter().collect()))
    }

    #[test]
    fn a_macro_that_writes_tests_is_settled_and_marks_them() {
        let definition = r#"macro_rules! cases {
            ($($name:ident: $value:expr,)*) => { $( #[test] fn $name() { assert_eq!(read($value).unwrap(), 1, "no"); } )* };
        }"#;
        assert_eq!(known(definition), Some((true, Vec::new())));
        assert_eq!(
            known("cases! { first: \"+1b\", second: a != b, }").map(|found| found.0),
            None,
            "the called macro itself is not one of the known"
        );
    }

    #[test]
    fn a_standard_macro_and_its_items_are_settled() {
        assert_eq!(
            known("thread_local! { static CLOCK: Cell<u8> = const { Cell::new(0) }; }"),
            Some((false, vec!["CLOCK".to_owned()]))
        );
        assert!(known("std::println!(\"{}\", core::stringify!(x))").is_some());
        assert!(known("macro_rules! set { ($k:ident) => { S { $k: vec![!($k)] } } }").is_some());
    }

    #[test]
    fn whatever_could_bring_a_source_file_stays_open() {
        for open in [
            "macro_rules! parts { ($($n:ident)*) => { $( mod $n; )* } }",
            "macro_rules! parts { () => { include!(\"parts.rs\"); } }",
            "macro_rules! parts { () => { other::vec![1]; } }",
            "macro_rules! parts { () => { mystery! { a } } }",
            "macro_rules! parts { ($m:ident) => { $m! { a } } }",
            "macro_rules! parts { () => { #[automod::dir(\"src\")] fn a() {} } }",
            "macro_rules! parts { ($(#[$m:meta])*) => { $(#[$m])* fn a() {} } }",
            "macro_rules! parts { () => { #[derive(Clone, Magic)] struct A; } }",
        ] {
            assert!(known(open).is_none(), "{open}");
        }
    }
}
