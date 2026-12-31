use code_contract::{Usage, WorkspacePath};

use super::{DECLARATIONS, IDENTIFIERS, declarations, read};

const PUBLIC_RE_EXPORTS: [(&str, &str, &str); 3] = [
    ("deserialize_safe", "wire::safe", "deserialize"),
    ("serialize_safe", "wire::safe", "serialize"),
    ("InternalShape", "crate::model", "Shape"),
];

#[test]
fn named_walk_keeps_preorder_and_stops_at_the_requested_subtree() {
    let text = "fn start() { fetch(1, 2); save(); } fn outside() {}";
    let tree = super::parse(text).expect("valid Rust");
    let function = tree.root_node().named_child(0).expect("first function");
    let nodes: Vec<_> = super::tree::nodes(function)
        .map(|node| (node.kind(), &text[node.byte_range()]))
        .collect();
    assert_eq!(nodes[0].0, "function_item");
    assert_eq!(
        nodes
            .iter()
            .filter_map(|(kind, text)| matches!(*kind, "identifier" | "integer_literal").then_some(*text))
            .collect::<Vec<_>>(),
        ["start", "fetch", "1", "2", "save"]
    );
    assert!(
        !nodes
            .iter()
            .any(|(kind, _)| matches!(*kind, "(" | "," | ";" | "}"))
    );
}

#[test]
fn public_grouped_and_renamed_uses_reach_the_file_outline_with_targets() {
    let source = "pub use wire::safe::{deserialize as deserialize_safe, serialize as serialize_safe};\n\
                  pub(crate) use crate::model::Shape as InternalShape;\n\
                  pub(super) use hidden::Secret;\n\
                  pub mod nested { pub use hidden::Nested; }\n\
                  use private::Local;";
    let tree = super::parse(source).expect("valid Rust");
    let exports = super::re_exports(
        tree.root_node(),
        source,
        code_contract::SyntaxReason::SemanticResponseOmitsFact,
    );
    let facts: Vec<_> = exports
        .iter()
        .map(|item| {
            (
                item.name.as_str(),
                item.from.as_str(),
                item.original.as_str(),
            )
        })
        .collect();
    assert_eq!(facts, PUBLIC_RE_EXPORTS);
    assert!(exports.iter().all(|item| item.end > item.start));
    let file = WorkspacePath::parse("src/lib.rs").unwrap();
    let outline = crate::syntax::outline::Outline { re_exports: exports.clone(), ..Default::default() };
    let outline = crate::shown::Text::new(&file, source)
        .file_outline(&outline)
        .unwrap();
    for (source, shown) in exports.iter().zip(&outline.re_exports) {
        assert_eq!(shown.name, source.name);
        assert_eq!(shown.from, source.from);
        assert_eq!(shown.original, source.original);
        let sources = shown.sources.as_ref().expect("Rust re-export sources");
        for fact in [
            &sources.name,
            &sources.from,
            &sources.original,
            &sources.span,
        ] {
            assert!(
                matches!(fact, code_contract::FactSource::Syntax { reason } if *reason == code_contract::SyntaxReason::SemanticResponseOmitsFact)
            );
        }
    }
}

#[test]
fn node_kinds_exist_in_the_pinned_grammar() {
    let language: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
    for kind in DECLARATIONS.iter().chain(IDENTIFIERS) {
        assert_ne!(language.id_for_node_kind(kind, true), 0, "{kind}");
    }
}

#[test]
fn declarations_use_the_grammar_name_fields_and_qualified_holders() {
    let text = "mod left { mod inner { fn work() {} } }\n\
                mod right { mod inner { fn work() {} } }\n\
                enum Shape { Dot, Shape, Square { side: u32 } }\n\
                union Data { member: u32 }\n\
                trait Show { fn paint(); type Item; }\n\
                impl<T> Show for crate::Geom<T> { fn paint() {} }\n\
                macro_rules! sample { () => {}; }\n\
                mod foo {\n\
                    pub fn foo() {}\n\
                }\n\
                mod records { struct Shape {} }\n\
                mod traits { trait Shape {} }\n\
                mod unions { union Shape { member: u32 } }";
    for (name, expected) in [
        ("foo.foo", &[9][..]),
        ("left.inner.work", &[1][..]),
        ("right.inner.work", &[2][..]),
        ("inner.work", &[1, 2][..]),
        ("Shape.Dot", &[3][..]),
        ("Shape.Shape", &[3][..]),
        ("Shape.side", &[][..]),
        ("Data.member", &[4][..]),
        ("Show.paint", &[5][..]),
        ("Show.Item", &[5][..]),
        ("Geom.paint", &[6][..]),
        ("sample", &[7][..]),
        ("records.Shape.Shape", &[][..]),
        ("traits.Shape.Shape", &[][..]),
        ("unions.Shape.Shape", &[][..]),
    ] {
        let name_parts: Vec<_> = name.split('.').map(str::to_owned).collect();
        let found = declarations(text, &name_parts).expect("valid Rust");
        let lines: Vec<_> = found
            .iter()
            .map(|item| text[..item.start].lines().count())
            .collect();
        assert_eq!(lines, expected, "{name}");
    }
}

const TEXT: &str = r#"
/// Mentions area in a doc comment.
#[allow(unused_variables)]
fn run<'held>(side: &'held u32) -> String {
// call(in a comment)
let s = Square::new(side); /* area(in a comment) */
let v: Vec<u32> = [1u32, 2].iter().map(|n| area(*n)).collect();
let letter = 'a';
let other = "area(in a string)";
match o { Some(y) => f::<u8>(y), None => 0 }
if let Some(z) = o { z } else { r#type }
format!("{s} {{no}} {v:?} {}", g(&letter));
let h: Box<dyn Fn(u32) -> u32> = make(); h(1);
let _ = self.field;
let Point { coordinate } = origin;
'label: loop { break 'label; }
let _ = g(1);
}
"#;

/// The identifiers of the text, each with its usage, as `word:usage`.
fn spelled(text: &str) -> Vec<String> {
    let read = read(text).expect("valid Rust");
    read.identifiers
        .iter()
        .map(|identifier| {
            let usage = read.usages.get(&identifier.start).copied();
            let call = if usage == Some(Usage::Call) {
                "call"
            } else {
                "other"
            };
            let declares = if identifier.declares {
                "declares"
            } else {
                call
            };
            format!("{}:{declares}", &text[identifier.start..identifier.end])
        })
        .collect()
}

#[test]
fn the_identifiers_of_code_are_found_and_no_comment_string_keyword_or_lifetime_holds_one() {
    let found = spelled(TEXT);
    let expected = [
        "run:declares",
        "side:other",
        "u32:other",
        "String:other",
        "s:other",
        "Square:other",
        "new:call",
        "side:other",
        "v:other",
        "Vec:other",
        "u32:other",
        "u32:other",
        "iter:call",
        "map:call",
        "n:other",
        "area:call",
        "n:other",
        "collect:call",
        "letter:other",
        "other:other",
        "o:other",
        "Some:other",
        "y:other",
        "f:call",
        "u8:other",
        "y:other",
        "None:other",
        "Some:other",
        "z:other",
        "o:other",
        "z:other",
        "type:other",
        "format:call",
        "s:other",
        "v:other",
        "g:call",
        "letter:other",
        "h:other",
        "Box:other",
        "Fn:other",
        "u32:other",
        "make:call",
        "h:call",
        "self:other",
        "field:other",
        "Point:other",
        "coordinate:other",
        "origin:other",
        "g:call",
    ];
    // A pattern, a bound and a lifetime are no call; the inline arguments are identifiers.
    let mut expected: Vec<String> = expected.iter().map(ToString::to_string).collect();
    expected.sort();
    let mut found_sorted = found.clone();
    found_sorted.sort();
    assert_eq!(found_sorted, expected, "{found:?}");
}

#[test]
fn macro_token_trees_keep_identifiers_and_skip_unescaped_keywords() {
    let source = "mirror!(else in ref move dyn extern r#type payload Self self);";
    assert_eq!(
        spelled(source),
        [
            "mirror:call",
            "type:other",
            "payload:other",
            "Self:other",
            "self:other"
        ]
    );
}

#[test]
fn a_name_that_is_declared_is_no_call_and_a_pattern_is_no_call() {
    let text = "fn f(x: u32) { let Some(a) = x; match x { Some(b) if b > 0 => g(b), _ => 0 } }";
    let calls: Vec<String> = spelled(text)
        .into_iter()
        .filter(|word| word.ends_with("call"))
        .collect();
    assert_eq!(calls, ["g:call"]);
}

#[test]
fn format_arguments_in_a_macro_keep_their_spans_and_skip_escaped_braces() {
    let text = r#"fn write_message() { write!(sink, "{named:?} {{escaped}}"); }"#;
    let read = read(text).expect("valid Rust");
    let known: Vec<_> = read
        .identifiers
        .iter()
        .filter_map(|item| text.get(item.start..item.end))
        .collect();
    assert_eq!(known, ["write_message", "write", "sink", "named"]);
}

#[test]
fn the_path_of_each_include_macro_is_read_in_code_and_inside_other_macro_bodies() {
    let text = "static A: &str = include_str!(\"../ui/message.rs\");\nconst B: &[u8] = include_bytes!(\"data.bin\");\nfn f() { vec![include_str!(\"x.md\")]; include_str!(concat!(\"a\", \"b\")); println!(\"message.rs\"); }\n";
    let paths: Vec<&str> = super::included_paths(text)
        .expect("the file parses")
        .into_iter()
        .map(|bytes| &text[bytes])
        .collect();
    assert_eq!(paths, ["../ui/message.rs", "data.bin", "x.md"]);
}

#[test]
fn rustdoc_examples_are_code_candidates_but_neither_prose_nor_new_outer_declarations() {
    let text = r#"//! A prose len().
//! ```
//! # let a = [0];
//! assert_eq!(a.len(), 1);
//! ```
/// ~~~rust,no_run
/// let len = "len"; // len
/// ~~~
/// ```text
/// wrong.len()
/// ```
fn f() {}
"#;
    let names = super::name_in_file(text, "len").unwrap();
    assert_eq!(names.code.len(), 2, "{:?}", names.code);
    assert!(names.code.contains(&(text.find("a.len").unwrap() + 2)));
    assert!(names.code.contains(&(text.find("let len").unwrap() + 4)));
    assert!(names.declares.is_empty());
}

#[test]
fn doctest_offsets_survive_indentation_unicode_and_crlf() {
    let code = "mod a {\r\n    /// π\r\n    /// ```rust\r\n    /// let _ = café.len();\r\n    /// ```\r\n    /// ```ignore\r\n    /// ignored.len();\r\n    /// ```\r\n    fn f() {}\r\n}";
    let found = super::name_in_file(code, "len").unwrap();
    assert_eq!(
        found.code,
        std::collections::HashSet::from([code.find("len").unwrap()])
    );
}

#[test]
fn doctest_method_homonyms_keep_distinct_candidate_positions() {
    let text = r"/// ```
/// # let map = std::collections::BTreeMap::<u8, u8>::new();
/// assert_eq!(map.len(), 0);
/// ```
fn map_example() {}

/// ```
/// # let vec = Vec::<u8>::new();
/// assert_eq!(vec.len(), 0);
/// ```
fn vec_example() {}

/// `len()` in a sentence is prose.
fn explanation() {}
";
    let found = super::name_in_file(text, "len").unwrap();
    assert_eq!(
        found.code,
        std::collections::HashSet::from([
            text.find("map.len").unwrap() + "map.".len(),
            text.find("vec.len").unwrap() + "vec.".len(),
        ]),
    );
    assert!(found.declares.is_empty());
}

#[test]
fn rustdoc_examples_skipped_only_on_some_targets_remain_candidates() {
    for mode in [
        "ignore-wasm",
        "should_panic,ignore-wasm",
        "ignore,ignore-wasm",
        "test_harness",
    ] {
        let text = format!("/// ```{mode}\n/// pool.install(|| {{}});\n/// ```\nfn f() {{}}\n");
        let found = super::name_in_file(&text, "install").unwrap();
        assert_eq!(
            found.code,
            std::collections::HashSet::from([text.find("install").unwrap()]),
            "{mode}"
        );
    }
}
