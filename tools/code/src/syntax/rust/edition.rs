//! The syntax tree of a Rust file under its target's edition.

use std::sync::LazyLock;

use code_contract::CompilerRegistrationKind;
use ra_ap_syntax::{
    AstNode, Edition, Parse, SourceFile, SyntaxKind, SyntaxNode, TextRange,
    ast::{self, HasAttrs, HasName},
};

use super::super::recent::Recent;

static PARSES: LazyLock<Recent<Edition, Parse<SourceFile>>> = LazyLock::new(Recent::new);

/// Parses syntax using the edition supplied by the Cargo target. The parse retains diagnostic
/// positions and any tree recovered from the text.
pub(crate) fn parse(text: &str, cargo_edition: Option<&str>) -> Result<Parse<SourceFile>, String> {
    let edition = cargo_edition
        .ok_or("Cargo did not supply a Rust edition for the source")?
        .parse::<Edition>()
        .map_err(|error| error.to_string())?;
    Ok(parse_as(text, edition))
}

pub(super) fn parse_as(text: &str, edition: Edition) -> Parse<SourceFile> {
    PARSES.of(text, edition, || SourceFile::parse(text, edition))
}

/// The existing graph reader can diagnose a rejected target without using recovered syntax as
/// module evidence. Every target instance for the file must agree on its edition.
pub(crate) fn accepted_target<'a>(text: &str, mut editions: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let edition = editions.next()?;
    let same = editions.all(|other| other == edition);
    (same && parse(text, Some(edition)).is_ok_and(|parsed| parsed.errors().is_empty())).then_some(edition)
}

/// rust-analyzer prints compiler expressions such as k#cfg in expansions.
/// Its own parser can verify that generated items add no source modules: no module, no further
/// macro call, and no attribute that a macro could expand. A function's attributes may also mark
/// a test, which only a settled test role admits.
pub(crate) fn function_expansion(text: &str, edition: &str, test_role_settled: bool) -> bool {
    use ast::HasModuleItem;
    let Ok(parsed) = parse(text, Some(edition)) else {
        return false;
    };
    let root = parsed.tree();
    if !parsed.errors().is_empty() || root.items().next().is_none() {
        return false;
    }
    let items = root
        .syntax()
        .descendants()
        .filter_map(ast::Item::cast)
        .all(|item| {
            let function = matches!(item, ast::Item::Fn(_))
                && (test_role_settled
                    || item
                        .attrs()
                        .all(|attr| attr.simple_name().as_deref() == Some("bench")));
            function || item.attrs().all(|attr| inert(&attr))
        });
    items && !root.syntax().descendants().any(opens_source)
}

/// The modules an expansion declares when it holds nothing but `mod name;` items without
/// attributes, as a macro that declares one module per file of a folder does. Each such module is
/// then read from its file as if it were written there.
pub(crate) fn declared_modules(text: &str, edition: &str) -> Option<Vec<String>> {
    use ast::HasModuleItem;
    let parsed = parse(text, Some(edition)).ok()?;
    if !parsed.errors().is_empty() {
        return None;
    }
    let names = parsed
        .tree()
        .items()
        .map(|item| match item {
            ast::Item::Module(module) if module.item_list().is_none() && module.attrs().next().is_none() => {
                Some(module.name()?.text().to_owned())
            }
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!names.is_empty()).then_some(names)
}

/// Built-in attributes that change no item set, attributes of the compiler's tool namespaces,
/// `cfg_attr` whose every attribute is such, and derives of the standard library, whose
/// output is one impl of a known trait. `cfg` may remove an item but never adds one.
fn inert(attr: &ast::Attr) -> bool {
    attr.meta()
        .is_some_and(|meta| meta.skip_cfg_attrs().iter().all(inert_meta))
}

/// Whether the attribute with this text, the part between its brackets, adds no item.
pub(crate) fn adds_no_item(attribute: &str) -> bool {
    SourceFile::parse(&format!("#[{attribute}] struct Item;"), Edition::CURRENT)
        .tree()
        .syntax()
        .descendants()
        .find_map(ast::Attr::cast)
        .is_some_and(|attr| inert(&attr))
}

fn inert_meta(meta: &ast::Meta) -> bool {
    if let Some(tool) = meta
        .path()
        .and_then(|path| path.qualifier()?.as_single_name_ref())
    {
        return TOOL_NAMESPACES.contains(&tool.text());
    }
    match meta.simple_name().as_deref() {
        Some("derive") => meta.as_simple_call().is_some_and(|(_, tree)| {
            let text = tree.syntax().text().to_string();
            text.trim_start_matches('(')
                .trim_end_matches(')')
                .split(',')
                .map(|path| path.trim().rsplit("::").next().unwrap_or_default())
                .all(|name| name.is_empty() || STANDARD_DERIVES.contains(&name))
        }),
        Some(name) => BUILT_IN.contains(&name),
        None => false,
    }
}

const BUILT_IN: [&str; 15] = [
    "doc",
    "allow",
    "warn",
    "deny",
    "forbid",
    "expect",
    "inline",
    "cold",
    "must_use",
    "track_caller",
    "repr",
    "non_exhaustive",
    "deprecated",
    "thread_local",
    "cfg",
];

/// Namespaces the compiler reserves for tools; an attribute macro cannot be named into them.
const TOOL_NAMESPACES: [&str; 4] = ["diagnostic", "clippy", "rustfmt", "rust_analyzer"];

const STANDARD_DERIVES: [&str; 9] = [
    "Clone",
    "Copy",
    "Debug",
    "Default",
    "PartialEq",
    "Eq",
    "PartialOrd",
    "Ord",
    "Hash",
];

/// Built-in macros that rust-analyzer prints unexpanded; each yields one expression from its
/// tokens and reads no source.
const LITERAL_MACROS: [&str; 9] = [
    "format_args",
    "const_format_args",
    "file",
    "line",
    "column",
    "module_path",
    "stringify",
    "concat",
    "option_env",
];

fn opens_source(node: SyntaxNode) -> bool {
    match node.kind() {
        // A module with a body loads no file; `mod name;` does.
        SyntaxKind::MODULE => ast::Module::cast(node).is_none_or(|module| module.item_list().is_none()),
        SyntaxKind::MACRO_CALL => ast::MacroCall::cast(node)
            .and_then(|call| call.path()?.segment()?.name_ref())
            .is_none_or(|name| !LITERAL_MACROS.contains(&name.text())),
        _ => false,
    }
}

/// Native registration or unresolved registration-like metadata attached to one declaration.
#[derive(PartialEq, Eq)]
pub(crate) struct RegistrationAttribute {
    pub(crate) declaration: std::ops::Range<usize>,
    pub(crate) attribute: std::ops::Range<usize>,
    pub(crate) conditional: bool,
    /// The native owner either establishes the marker or says why its meaning is unresolved.
    pub(crate) kind: Result<CompilerRegistrationKind, &'static str>,
}

/// The registration attributes of a file whose edition cannot matter: every edition that parses
/// the file reads the same ones. An edition that does not parse it is not the edition it is
/// compiled in. `None` when no edition parses it or two disagree, so its Cargo target must say.
pub(crate) fn edition_free_registrations(text: &str) -> Option<Vec<RegistrationAttribute>> {
    let mut readings = Edition::iter().filter_map(|edition| registration_attributes(text, &edition.to_string()).ok());
    let first = readings.next()?;
    readings.all(|reading| reading == first).then_some(first)
}

/// Rust's attribute AST expands nested `cfg_attr` metas without evaluating their predicates.
pub(crate) fn registration_attributes(text: &str, edition: &str) -> Result<Vec<RegistrationAttribute>, String> {
    let parsed = parse(text, Some(edition))?;
    if !parsed.errors().is_empty() {
        return Err(format!(
            "Rust attributes could not be read in Cargo edition {edition}: {:?}",
            parsed.errors()
        ));
    }
    let bytes = |range: TextRange| crate::syntax::byte(u32::from(range.start()))..crate::syntax::byte(u32::from(range.end()));
    Ok(parsed
        .tree()
        .syntax()
        .descendants()
        .filter_map(|node| {
            let (markers, evidence) = match node.kind() {
                SyntaxKind::STATIC => (["global_allocator", "r#global_allocator"], Ok(CompilerRegistrationKind::GlobalAllocator)),
                SyntaxKind::FN => (["test", "r#test"], Err("ra_ap_syntax found a test-like attribute on this declaration; compiler harness binding, entry uses and cfg activation are not accounted for by the language provider")),
                _ => return None,
            };
            Some((ast::AnyHasAttrs::cast(node.clone())?, ast::AnyHasName::cast(node)?.name()?, markers, evidence))
        })
        .flat_map(|(item, name, markers, evidence)| {
            let conditional = item
                .syntax()
                .ancestors()
                .filter_map(ast::AnyHasAttrs::cast)
                .flat_map(|node| node.attrs())
                .any(|attr| {
                    matches!(
                        attr.meta().and_then(|meta| meta.simple_name()).as_deref(),
                        Some("cfg" | "cfg_attr" | "r#cfg" | "r#cfg_attr")
                    )
                });
            let declaration = bytes(name.syntax().text_range());
            item.attrs().filter_map(move |attr| {
                let metas = attr.skip_cfg_attrs();
                let known = metas.iter().any(|meta| {
                    meta.as_simple_atom().is_some_and(|name| markers.contains(&name.as_str()))
                });
                let opaque = metas.iter().any(|meta| {
                    meta.as_simple_call()
                        .is_some_and(|(name, _)| name == "r#cfg_attr")
                });
                let kind = known.then_some(evidence).or_else(|| opaque.then_some(Err("ra_ap_syntax left opaque cfg metadata on this declaration; compiler registration and activation cannot be determined")))?;
                Some(RegistrationAttribute {
                    declaration: declaration.clone(),
                    attribute: bytes(attr.syntax().text_range()),
                    conditional,
                    kind,
                })
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use ra_ap_syntax::ast::HasModuleItem;

    use super::{accepted_target, edition_free_registrations, parse};

    #[test]
    fn registrations_need_no_edition_when_every_edition_that_parses_the_file_agrees() {
        let read = |text| edition_free_registrations(text).map(|found| found.len());
        assert_eq!(read("#[test] fn case() {}"), Some(1));
        assert_eq!(read("fn case() {}"), Some(0));
        assert_eq!(
            read("fn gen() {} #[test] fn case() {}"),
            Some(1),
            "the 2024 edition reserves gen"
        );
        assert_eq!(read("#[test] fn case( {"), None, "no edition parses it");
    }

    #[test]
    fn native_expansion_distinguishes_compiler_expressions_from_extra_source() {
        let known = |source| super::function_expansion(source, "2024", true);
        assert!(known(
            "#[test] fn case() { if k#cfg(unix) { use_bytes(k#include_bytes); } }"
        ));
        assert!(!known("#[path = \"missing.rs\"] mod extra;"));
        assert!(!known("fn case() { mod extra; }"));
        assert!(!known("fn case() {"));
        assert!(!known(""));
        assert!(!super::function_expansion(
            "#[test] fn generated() {}",
            "2024",
            false
        ));
    }

    #[test]
    fn an_expansion_of_plain_module_declarations_names_its_modules() {
        let declared = |source| super::declared_modules(source, "2021");
        assert_eq!(
            declared("mod action;\n\npub mod app_settings;\n"),
            Some(vec!["action".to_owned(), "app_settings".to_owned()])
        );
        assert_eq!(
            declared("#[path = \"elsewhere.rs\"] mod action;"),
            None,
            "a path attribute moves the file"
        );
        assert_eq!(
            declared("mod action; fn helper() {}"),
            None,
            "other items stay open"
        );
        assert_eq!(declared("mod inline {}"), None);
        assert_eq!(declared("mod action"), None);
        assert_eq!(declared(""), None);
    }

    #[test]
    fn tool_attributes_conditional_docs_and_literal_macros_add_no_source() {
        let closed = |source| super::function_expansion(source, "2024", false);
        assert!(closed(
            "#[diagnostic::do_not_recommend] #[allow(non_snake_case)] impl<T> Handler for T {}"
        ));
        assert!(closed(
            "#[cfg_attr(docsrs, doc(cfg(feature = \"json\")))] #[cfg(feature = \"json\")] pub struct JsonRejection;"
        ));
        assert!(closed(
            "const KEY: u8 = { #[thread_local] static VALUE: u8 = 0; 0 };"
        ));
        assert!(closed(
            "const AT: (&str, &str) = (tracing_core::__macro_support::file!(), module_path!());"
        ));
        assert!(
            !closed("#[cfg_attr(feature = \"rt\", tokio::main)] async fn main() {}"),
            "cfg_attr can apply an attribute macro"
        );
        assert!(!closed(
            "#[cfg_attr(docsrs, derive(Serialize))] struct Wire;"
        ));
        assert!(
            !closed("type Buffer = [u8; count_ident!(a b)];"),
            "a macro rust-analyzer left unexpanded can emit anything"
        );
    }

    #[test]
    fn generated_types_and_impls_with_inert_attributes_add_no_source() {
        let closed = |source| super::function_expansion(source, "2024", false);
        assert!(closed(
            "#[derive(Clone, Debug, core::hash::Hash)] pub struct Tuple2Combination<I> { iter: I }\n\
             impl<I: Iterator> Iterator for Tuple2Combination<I> { type Item = (I::Item,); #[inline] fn next(&mut self) -> Option<Self::Item> { None } }"
        ));
        assert!(closed(
            "#[doc = \"generated\"] #[allow(dead_code)] const LIMIT: usize = 4;"
        ));
        assert!(
            !closed("#[derive(Serialize)] struct Wire;"),
            "a derive outside std can emit any item"
        );
        assert!(
            !closed("#[tokio::main] async fn main() {}"),
            "a path attribute is a macro"
        );
        assert!(!closed("#[path = \"extra.rs\"] mod extra;"));
        assert!(!closed("struct S; impl S { fn f() { other_macro!(); } }"));
        assert!(
            !closed("#[test] fn generated() {}"),
            "an unsettled test role still needs its answer"
        );
    }

    #[test]
    fn allocator_attributes_keep_exact_static_association_and_ignore_look_alikes() {
        let source = r#"
#[global_allocator]
static MANAGED: System = System;
static SIBLING: u8 = 0;
#[cfg_attr(any(), cfg_attr(all(), global_allocator))]
static CONDITIONAL: System = System;
#[cfg_attr(global_allocator, allow(dead_code))]
static CONDITION_ONLY: u8 = 0;
#[doc = "global_allocator"]
static TEXT_ONLY: u8 = 0;
#[custom::global_allocator]
static QUALIFIED: u8 = 0;
#[r#global_allocator]
static RAW: System = System;
#[cfg(any())]
mod scoped {
    #[global_allocator]
    static ENCLOSED: System = System;
}
#[cfg(any())]
#[global_allocator]
static ATTACHED: System = System;
"#;
        let attrs = super::registration_attributes(source, "2024").expect("parsed registration syntax");
        let names: Vec<_> = attrs
            .iter()
            .map(|entry| &source[entry.declaration.clone()])
            .collect();
        assert_eq!(
            names,
            ["MANAGED", "CONDITIONAL", "RAW", "ENCLOSED", "ATTACHED"]
        );
        assert_eq!(
            attrs
                .iter()
                .map(|entry| entry.conditional)
                .collect::<Vec<_>>(),
            [false, true, false, true, true]
        );
        assert_eq!(
            &source[attrs[1].attribute.clone()],
            "#[cfg_attr(any(), cfg_attr(all(), global_allocator))]"
        );
    }

    #[test]
    fn a_crate_cfg_is_context_for_its_allocator_registration() {
        let source = "#![cfg(any())]\n#[global_allocator]\nstatic MANAGED: System = System;";
        let attrs = super::registration_attributes(source, "2024").expect("parsed crate attributes");
        assert_eq!(attrs.len(), 1);
        assert!(attrs[0].conditional);
    }

    #[test]
    fn rust_2015_admits_legacy_macro_names() {
        let text = "fn gen() { let _ = try!(Ok::<(), ()>(())); let _ = str!(); }";
        let old = parse(text, Some("2015")).expect("Cargo edition");
        assert!(old.errors().is_empty(), "{:?}", old.errors());
        let modern = parse(text, Some("2024")).expect("Cargo edition");
        assert_ne!(modern.errors(), []);
    }

    #[test]
    fn rust_2024_admits_async_gen_and_raw_identifiers() {
        let text = "async fn demo() { let r#gen = gen { yield 1; }; }";
        let modern = parse(text, Some("2024")).expect("Cargo edition");
        assert!(modern.errors().is_empty(), "{:?}", modern.errors());
        let old = parse(text, Some("2015")).expect("Cargo edition");
        assert_ne!(old.errors(), []);
    }

    #[test]
    fn a_syntax_error_preserves_the_recoverable_items() {
        let parsed = parse("fn broken() { let value = ; } fn kept() {}", Some("2024")).expect("Cargo edition");
        assert_ne!(parsed.errors(), []);
        assert_eq!(parsed.tree().items().count(), 2);
    }

    #[test]
    fn conflicting_target_editions_do_not_admit_a_parse() {
        assert_eq!(
            accepted_target("fn demo() {}", ["2015", "2024"].into_iter()),
            None
        );
    }

    #[test]
    fn the_parser_requires_an_admitted_edition() {
        for edition in [None, Some("2027")] {
            let reason = parse("fn main() {}", edition).expect_err("the edition was not admitted");
            assert!(reason.contains("edition"), "{reason}");
        }
    }
}
