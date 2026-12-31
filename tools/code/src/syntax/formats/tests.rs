use super::link::{DocumentTarget, document_target};
use super::{Destination, Document, Format, Item, Kind, ParseFailure, StyleName};
use code_contract::WorkspacePath;

pub(super) fn named(items: &[Item]) -> Vec<(&str, Kind)> {
    items
        .iter()
        .map(|item| (item.name.as_str(), item.kind))
        .collect()
}

pub(super) fn links<'a>(document: &'a Document, source: &'a str) -> Vec<(&'a str, &'a Destination)> {
    document
        .links
        .iter()
        .map(|link| (&source[link.at.clone()], &link.target))
        .collect()
}

fn service_mapping(format: Format, source: &str) -> Document {
    let document = format.parse(source).expect("valid service mapping");
    assert_eq!(
        named(&document.items),
        [("service", Kind::Key), ("items", Kind::Key)]
    );
    assert_eq!(document.links, []);
    document
}

#[test]
fn json_key() {
    let source = r#"{"service":{"host":"not a declaration","a.b":true,"\u0069d":1},"items":[{"":0}]}"#;
    let document = service_mapping(Format::JSON, source);
    assert_eq!(
        named(&document.items[0].members),
        [("host", Kind::Key), ("a.b", Kind::Key), ("id", Kind::Key)]
    );
    assert_eq!(named(&document.items[1].members), [("", Kind::Key)]);
    assert_eq!(
        &source[document.items[0].members[2].at.clone()],
        r#""\u0069d""#
    );
    assert_eq!(
        Format::JSON.parse(r#"{"host":}"#).unwrap_err(),
        ParseFailure::Syntax
    );
    assert_eq!(
        Format::JSON.parse(r#"{"host":1} {"host":2}"#).unwrap_err(),
        ParseFailure::Syntax
    );
}

#[test]
fn a_json_object_with_a_duplicate_key_names_the_unread_key() {
    let source = r#"{"service":{"id":1,"id":2}}"#;
    let document = Format::JSON
        .parse(source)
        .expect("JSON with duplicate keys");
    let [unread] = document.unread.as_slice() else {
        panic!("{document:?}");
    };
    assert_eq!(&source[unread.at.clone()], "\"id\"");
    assert_eq!(unread.reason, "a JSON object repeats this key");
}

#[test]
fn yaml_key() {
    let source = "service:\n  host: ignored\n  'a''b': ok\n  \"a.b\": true\nitems: [{id: 1}]\n";
    let document = service_mapping(Format::YAML, source);
    assert_eq!(
        named(&document.items[0].members),
        [("host", Kind::Key), ("a'b", Kind::Key), ("a.b", Kind::Key)]
    );
    assert_eq!(named(&document.items[1].members), [("id", Kind::Key)]);
    assert_eq!(&source[document.items[0].members[1].at.clone()], "'a''b'");
    assert_eq!(
        Format::YAML.parse("service: [host,").unwrap_err(),
        ParseFailure::Syntax
    );
}

#[test]
fn html_key() {
    let source = r#"<main id="entry"><a href="guide.md#install">Guide</a><style>:root { --theme: blue }</style><script>function boot() {}</script></main>"#;
    let document = Format::HTML.parse(source).expect("HTML");
    let entry = &document.items[0];
    assert_eq!(named(&document.items), [("main", Kind::Element)]);
    assert_eq!(
        named(&entry.members),
        [
            ("entry", Kind::Anchor),
            ("a", Kind::Element),
            ("style", Kind::Element),
            ("script", Kind::Element)
        ]
    );
    assert_eq!(
        named(&entry.members[2].members),
        [(":root", Kind::Selector)]
    );
    assert_eq!(
        named(&entry.members[2].members[0].members),
        [("--theme", Kind::CustomProperty)]
    );
    let boot = &entry.members[3].members[0];
    assert_eq!(
        (boot.name.as_str(), boot.kind, &source[boot.at.clone()]),
        ("boot", Kind::Function, "boot")
    );
    assert_eq!(
        links(&document, source),
        [
            (
                "entry",
                &Destination::StyleName(StyleName::Id, "entry".into())
            ),
            (
                "guide.md#install",
                &Destination::Link("guide.md#install".into())
            )
        ]
    );
}

#[test]
fn html_uses_the_declared_script_media_type() {
    let source = r#"<script type="application/json">{"setting":true}</script>"#;
    let document = Format::HTML.parse(source).expect("HTML");
    let script = &document.items[0];
    assert_eq!(named(&script.members), [("setting", Kind::Key)]);
    assert_eq!(&source[script.members[0].at.clone()], "\"setting\"");
    assert_eq!(document.unparsed_injections, []);
}

#[test]
fn css_key() {
    let source =
        r#":root { --theme: blue } .card { color: var(--theme); background: url("a.svg"); content: "var(--ignored)"; }"#;
    let document = Format::CSS.parse(source).expect("CSS");
    assert_eq!(
        named(&document.items),
        [(":root", Kind::Selector), (".card", Kind::Selector)]
    );
    assert_eq!(
        named(&document.items[0].members),
        [("--theme", Kind::CustomProperty)]
    );
    assert_eq!(
        links(&document, source),
        [
            ("--theme", &Destination::CustomProperty("--theme".into())),
            ("a.svg", &Destination::Link("a.svg".into())),
        ]
    );
}

#[test]
fn document_links_resolve_within_the_workspace() {
    let source = WorkspacePath::parse("manual/welcome.md").unwrap();
    for (raw, target, anchor) in [
        ("#a%20b", "manual/welcome.md", Some("a b")),
        (
            "../index.html?theme=light#overview",
            "index.html",
            Some("overview"),
        ),
        ("read%20me.md", "manual/read me.md", None),
        ("%23name.md", "manual/#name.md", None),
    ] {
        assert_eq!(
            document_target(&source, raw),
            DocumentTarget::Local { file: WorkspacePath::parse(target).unwrap(), anchor: anchor.map(str::to_owned) }
        );
    }
    for raw in [
        "https://outside.invalid/guide.md",
        "//outside.invalid/guide.md",
        "data:image/png,bytes",
    ] {
        assert_eq!(document_target(&source, raw), DocumentTarget::External);
    }
    for raw in [
        "../../outside.md",
        "/guide.md",
        "%2fetc",
        "%5cmanual",
        "../%2e%2e/outside.md",
    ] {
        assert_eq!(document_target(&source, raw), DocumentTarget::Unresolved);
    }
}

#[path = "tests/css.rs"]
mod css;
#[path = "tests/markdown.rs"]
mod markdown;
#[path = "tests/markup.rs"]
mod markup_uses;
#[path = "tests/sql.rs"]
mod sql;
