use super::super::css::unescaped;
use super::super::{Destination, Document, Format, Kind, ParseFailure, StyleName};

fn read(source: &str) -> Document {
    Format::CSS.parse(source).expect("CSS")
}

/// Each declaration as its holders and name, with its kind and the source text of its name.
fn declared<'a>(document: &Document, source: &'a str) -> Vec<(String, Kind, &'a str)> {
    document
        .declarations()
        .into_iter()
        .map(|(parts, item)| (parts.join(" > "), item.kind, &source[item.at.clone()]))
        .collect()
}

fn unread<'a>(document: &Document, source: &'a str) -> Vec<&'a str> {
    document
        .unread
        .iter()
        .map(|unread| &source[unread.at.clone()])
        .collect()
}

const TAILWIND: &str = r#"@import "tailwindcss";
@custom-variant dark (&:is(.dark *));
@plugin "@tailwindcss/typography";
@theme inline {
  --color-primary: hsl(var(--primary));
}
.btn { color: var(--color-primary); }
"#;

#[test]
fn a_tailwind_v4_file_is_read_with_its_unknown_at_rules_left_unread() {
    let document = read(TAILWIND);
    assert_eq!(
        unread(&document, TAILWIND),
        [
            "@custom-variant dark (&:is(.dark *));",
            r#"@plugin "@tailwindcss/typography";"#
        ]
    );
    assert!(
        document.unread[0]
            .reason
            .starts_with("tree-sitter-css 0.25.0 does not read")
    );
    assert_eq!(
        declared(&document, TAILWIND)
            .into_iter()
            .map(|(name, kind, _)| (name, kind))
            .collect::<Vec<_>>(),
        [
            ("@theme inline".to_owned(), Kind::Namespace),
            (
                "@theme inline > --color-primary".to_owned(),
                Kind::CustomProperty
            ),
            (".btn".to_owned(), Kind::Selector),
            (".btn > btn".to_owned(), Kind::Class),
        ]
    );
}

#[test]
fn the_uses_of_a_tailwind_file_survive_its_unread_statements() {
    let document = read(TAILWIND);
    let links = super::links(&document, TAILWIND);
    assert_eq!(
        links,
        [
            ("tailwindcss", &Destination::Link("tailwindcss".into())),
            (
                "--primary",
                &Destination::CustomProperty("--primary".into())
            ),
            (
                "--color-primary",
                &Destination::CustomProperty("--color-primary".into())
            ),
        ]
    );
}

#[test]
fn an_unknown_at_rule_inside_a_block_is_unread_alone() {
    let source = "@layer base {\n  @custom-variant dark (&:is(.dark *));\n  .a { --x: 1 }\n}\n";
    let document = read(source);
    assert_eq!(
        unread(&document, source),
        ["@custom-variant dark (&:is(.dark *));"]
    );
    assert_eq!(
        declared(&document, source)
            .into_iter()
            .map(|(name, ..)| name)
            .collect::<Vec<_>>(),
        [".a", ".a > a", ".a > --x"]
    );
}

#[test]
fn a_string_a_comment_and_a_url_do_not_end_an_unread_statement() {
    let source = "@plugin \"a;b}\" /* ; } */ url(x;y);\n.k { --z: 2 }\n";
    let document = read(source);
    assert_eq!(
        unread(&document, source),
        ["@plugin \"a;b}\" /* ; } */ url(x;y);"]
    );
    assert!(declared(&document, source).contains(&(".k > --z".to_owned(), Kind::CustomProperty, "--z")));
}

#[test]
fn an_unclosed_block_is_one_unread_statement() {
    let source = ".ok { --a: 1 }\n@custom-variant x { .y { color: red }\n";
    let document = read(source);
    assert_eq!(
        unread(&document, source),
        ["@custom-variant x { .y { color: red }"]
    );
    assert!(
        declared(&document, source)
            .iter()
            .any(|(_, _, name)| *name == "--a")
    );
}

#[test]
fn a_stray_closing_brace_is_a_failure_to_read_the_file() {
    assert_eq!(
        Format::CSS.parse(".a { } }").unwrap_err(),
        ParseFailure::Syntax
    );
}

#[test]
fn classes_ids_and_keyframes_are_declared_inside_their_rules() {
    let source =
        "#main.card > a:hover, .card.wide { --brand: blue }\n@keyframes fade { from { opacity: 0 } to { opacity: 1 } }\n";
    let document = read(source);
    let names = declared(&document, source);
    let found = |kind| {
        names
            .iter()
            .filter(|(_, found, _)| *found == kind)
            .map(|(holder, _, name)| (holder.as_str(), *name))
            .collect::<Vec<_>>()
    };
    let rule = "#main.card > a:hover, .card.wide";
    assert_eq!(
        found(Kind::Class),
        [
            (&*format!("{rule} > card"), "card"),
            (&*format!("{rule} > card"), "card"),
            (&*format!("{rule} > wide"), "wide"),
        ]
    );
    assert_eq!(found(Kind::Id), [(&*format!("{rule} > main"), "main")]);
    assert_eq!(found(Kind::Keyframes), [("fade", "fade")]);
    assert_eq!(
        found(Kind::CustomProperty),
        [(&*format!("{rule} > --brand"), "--brand")]
    );
}

#[test]
fn a_class_extent_holds_its_dot() {
    let source = "a.b {}";
    let document = read(source);
    let class = &document.items[0].members[0];
    assert_eq!(
        (&source[class.at.clone()], &source[class.extent.clone()]),
        ("b", ".b")
    );
}

#[test]
fn css_escapes_spell_the_name_that_markup_uses() {
    for (raw, name) in [
        (r"sm\:flex", "sm:flex"),
        (r"\31 0", "10"),
        (r"a\000041b", "aAb"),
        (r"w-1\/2", "w-1/2"),
        ("plain", "plain"),
    ] {
        assert_eq!(unescaped(raw), name, "{raw}");
    }
    let source = r".sm\:flex { }";
    assert_eq!(read(source).items[0].members[0].name, "sm:flex");
}

fn uses<'a>(document: &Document, source: &'a str) -> Vec<(&'a str, Destination)> {
    document
        .links
        .iter()
        .map(|link| (&source[link.at.clone()], link.target.clone()))
        .collect()
}

#[test]
fn tailwind_functions_that_read_a_theme_token_are_uses_of_it() {
    let source = ".d { color: --theme(--color-brand inline); width: --spacing(4); border: theme(--color-edge); }\n";
    assert_eq!(
        uses(&read(source), source),
        [
            (
                "--color-brand",
                Destination::CustomProperty("--color-brand".into())
            ),
            ("--spacing", Destination::CustomProperty("--spacing".into())),
            (
                "--color-edge",
                Destination::CustomProperty("--color-edge".into())
            ),
        ]
    );
}

#[test]
fn a_property_rule_declares_the_custom_property_it_registers() {
    let source = "@property --reg { syntax: \"<length>\"; inherits: false; initial-value: 0px; }\n:root { --reg: 1px; }\n";
    let document = read(source);
    assert_eq!(
        declared(&document, source)
            .into_iter()
            .filter(|(_, kind, _)| *kind == Kind::CustomProperty)
            .map(|(_, _, name)| name)
            .collect::<Vec<_>>(),
        ["--reg", "--reg"]
    );
}

#[test]
fn a_custom_property_that_holds_an_animation_names_its_keyframes() {
    let source = "@theme { --animate-wiggle: wiggle 1s ease-in-out infinite; }\n.a { animation: 1s var(--anim); }\n";
    let found = uses(&read(source), source);
    assert!(
        found.contains(&(
            "wiggle",
            Destination::StyleName(StyleName::Keyframes, "wiggle".into())
        )),
        "{found:?}"
    );
}

#[test]
fn apply_names_the_classes_it_applies_without_their_variants() {
    let source = ".z { @apply btn hover:btn-lg !card px-2; }\n.y { @apply one; }\n";
    let found = uses(&read(source), source);
    let class = |name: &str| Destination::StyleName(StyleName::Class, name.into());
    assert_eq!(
        found,
        [
            ("btn", class("btn")),
            ("hover:btn-lg", class("btn-lg")),
            ("!card", class("card")),
            ("px-2", class("px-2")),
            ("one", class("one")),
        ]
    );
}

#[test]
fn a_media_query_the_grammar_misreads_leaves_its_block_read() {
    let source = "#logo { @media (width >= 40em) { block-size: var(--footer-height); } }\n";
    let document = read(source);
    assert_eq!(unread(&document, source), ["(width >= 40em)"]);
    let found = uses(&document, source);
    assert!(
        found.contains(&(
            "--footer-height",
            Destination::CustomProperty("--footer-height".into())
        )),
        "{found:?}"
    );
}

#[test]
fn a_keyframe_step_with_a_fractional_percentage_is_read_whole() {
    let source = "@keyframes submitting {\n  0% { a: var(--x) }\n  12.5% { a: var(--y) }\n  37.5%, 50% { a: var(--z) }\n}\n";
    let document = read(source);
    assert!(
        document.unread.is_empty(),
        "{:?}",
        unread(&document, source)
    );
    let names: Vec<_> = uses(&document, source)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["--x", "--y", "--z"]);
}

#[test]
fn a_nested_selector_the_grammar_misreads_leaves_its_block_read() {
    let source = ".btn { [aria-busy] &:disabled { animation: submitting 1s; color: var(--x) } }\n@keyframes submitting { to { opacity: 1 } }\n";
    let document = read(source);
    assert_eq!(unread(&document, source), ["[aria-busy] &:disabled"]);
    let found = uses(&document, source);
    assert!(
        found.contains(&(
            "submitting",
            Destination::StyleName(StyleName::Keyframes, "submitting".into())
        )),
        "{found:?}"
    );
    assert!(
        found.contains(&("--x", Destination::CustomProperty("--x".into()))),
        "{found:?}"
    );
}

#[test]
fn composes_names_the_classes_it_takes_in_up_to_from() {
    let source = ".a { composes: one two from \"./x.css\"; }\n.b { composes: three; }\n";
    let found = uses(&read(source), source);
    let class = |name: &str| Destination::StyleName(StyleName::Class, name.into());
    assert_eq!(
        found
            .iter()
            .filter(|(_, target)| matches!(target, Destination::StyleName(StyleName::Class, _)))
            .cloned()
            .collect::<Vec<_>>(),
        [
            ("one", class("one")),
            ("two", class("two")),
            ("three", class("three"))
        ]
    );
}
