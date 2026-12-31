use super::super::{Destination, Document, Format, StyleName};

/// Each class or id use of a document: what it names (or the prefix of what it may name) and the
/// source text it sits on.
fn uses<'a>(document: &Document, source: &'a str) -> Vec<(String, &'a str)> {
    document
        .links
        .iter()
        .filter_map(|link| {
            let label = match &link.target {
                Destination::StyleName(StyleName::Class, name) => format!("class {name}"),
                Destination::StyleName(StyleName::Id, name) => format!("id {name}"),
                Destination::DynamicStyleName(StyleName::Class, prefix) => format!("dynamic class {prefix}*"),
                Destination::DynamicStyleName(StyleName::Id, prefix) => format!("dynamic id {prefix}*"),
                _ => return None,
            };
            Some((label, &source[link.at.clone()]))
        })
        .collect()
}

fn tsx(source: &str) -> Document {
    Format::markup_of(std::path::Path::new("a.tsx"))
        .expect("TSX")
        .parse(source)
        .expect("TSX")
}

fn template(source: &str) -> Document {
    Format::markup_of(std::path::Path::new("a.svelte"))
        .expect("component")
        .parse(source)
        .expect("template")
}

#[test]
fn an_html_class_attribute_names_each_word_and_an_expression_is_dynamic() {
    let source = r#"<div class="btn  card {{ extra }} on" id="main"></div>"#;
    let document = Format::HTML.parse(source).expect("HTML");
    assert_eq!(
        uses(&document, source),
        [
            ("class btn".to_owned(), "btn"),
            ("class card".to_owned(), "card"),
            ("dynamic class *".to_owned(), "{{ extra }}"),
            ("class on".to_owned(), "on"),
            ("id main".to_owned(), "main"),
        ]
    );
}

#[test]
fn a_jsx_class_name_reads_the_strings_that_a_joining_call_is_made_of() {
    let source = r#"const a = <p className="btn p-4" id="top" />;
const b = <p className={cn("one two", on && "three", { four: x, "five six": y, seven }, className)} />;
const c = <p className={variant} />;
const d = <p className={`bg-${color} fixed ${size}`} />;
const e = <p className={props.className} classList={{ eight: x }} />;
"#;
    let found = uses(&tsx(source), source);
    let named: Vec<_> = found.iter().map(|(label, _)| label.as_str()).collect();
    assert_eq!(
        named,
        [
            "class btn",
            "class p-4",
            "id top",
            "class one",
            "class two",
            "class three",
            "class four",
            "class five",
            "class six",
            "class seven",
            "dynamic class *",
            "dynamic class bg-*",
            "class fixed",
            "dynamic class *",
            "class eight",
        ]
    );
    assert_eq!(found[10].1, "variant");
    assert_eq!(found[11].1, "${color}");
}

#[test]
fn a_substitution_that_is_a_word_of_its_own_gives_the_names_its_expression_may_have() {
    let source = r#"const a = <p className={`w-64 ${open ? 'block' : 'hidden'} z-1 ${on && "bold"} ${manrope.className} ${size}`} />;
const b = <p className={`${a} bg-${b} ${c}-x ${d}${e}`} />;
"#;
    let named: Vec<_> = uses(&tsx(source), source)
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert_eq!(
        named,
        [
            "class w-64",
            "class block",
            "class hidden",
            "class z-1",
            "class bold",
            "dynamic class *",
            "dynamic class *",
            "dynamic class bg-*",
            "dynamic class *",
            "dynamic class *",
            "dynamic class *",
        ]
    );
}

#[test]
fn a_class_from_a_constant_that_the_file_binds_once_is_the_value_it_holds() {
    let source = r#"const width = "w-64 p-2";
const joined = cn(width, on && "bold");
const once = <p className={width} />;
const twice = <p className={joined} />;
function f(parameter: string) { return <p className={parameter} />; }
let changing = "plain";
const c = <p className={changing} />;
const tone = "shadowed";
function g(tone: string) { return <p className={tone} />; }
const loop1 = loop2;
const loop2 = loop1;
const d = <p className={loop1} />;
"#;
    let document = tsx(source);
    let found = uses(&document, source);
    let named: Vec<_> = found
        .iter()
        .map(|(label, at)| format!("{label} {at}"))
        .collect();
    assert_eq!(
        named,
        [
            "class w-64 w-64",
            "class p-2 p-2",
            "class bold bold",
            "dynamic class * parameter",
            "dynamic class * changing",
            "dynamic class * tone",
            "dynamic class * loop1",
        ]
    );
    let strings: Vec<_> = document
        .strings
        .iter()
        .map(|at| &source[at.clone()])
        .collect();
    assert_eq!(strings, ["plain", "shadowed"]);
}

#[test]
fn a_string_of_code_that_no_class_attribute_reads_is_kept_for_a_search() {
    let source = r#"const css = "var(--brand)"; const a = <p className="btn">{"hello"}</p>;"#;
    let document = tsx(source);
    let strings: Vec<_> = document
        .strings
        .iter()
        .map(|at| &source[at.clone()])
        .collect();
    assert_eq!(strings, ["var(--brand)", "hello"]);
}

#[test]
fn a_component_template_reads_classes_directives_and_expressions_with_spaces() {
    let source = r#"<div class="btn {on ? 'a' : 'b'} c" class:sel={x} id="m" :class="{ vue: on, 'v-w': off }"></div>
<Icon class={cn("p", className)} class={`x ${y}`} />
<style>.btn { color: var(--brand); }</style>
"#;
    let document = template(source);
    let found = uses(&document, source);
    let named: Vec<_> = found.iter().map(|(label, _)| label.as_str()).collect();
    assert_eq!(
        named,
        [
            "class btn",
            "class a",
            "class b",
            "class c",
            "class sel",
            "id m",
            "class vue",
            "class v-w",
            "class p",
            "class x",
            "dynamic class *",
        ]
    );
    assert_eq!((found[1].1, found[2].1), ("a", "b"));
    assert!(
        document
            .links
            .iter()
            .any(|link| link.target == Destination::CustomProperty("--brand".into()))
    );
}

fn read_as(path: &str, source: &str) -> Document {
    Format::markup_of(std::path::Path::new(path))
        .expect("a markup reader")
        .parse(source)
        .expect("a document")
}

#[test]
fn an_erb_view_names_its_static_classes_and_leaves_its_tags_as_strings() {
    let source = r#"<div class="panel <%= "shake" if flash[:alert] %> <%= tone %>" id="main"><% items.each do |item| %><p class="row <%= "row--#{item.kind}" unless item.plain? %>"><%= item.name %></p><% end %></div>"#;
    let document = read_as("app/views/a.html.erb", source);
    assert_eq!(
        uses(&document, source),
        [
            ("class panel".to_owned(), "panel"),
            ("class shake".to_owned(), "shake"),
            ("dynamic class *".to_owned(), "%= tone %"),
            ("id main".to_owned(), "main"),
            ("class row".to_owned(), "row"),
            (
                "dynamic class row--*".to_owned(),
                r#"row--#{item.kind}" unless item.plain? %>"#
            ),
        ]
    );
    let strings: Vec<_> = document
        .strings
        .iter()
        .map(|at| &source[at.clone()])
        .collect();
    assert!(
        strings.contains(&r#"<%= "shake" if flash[:alert] %>"#),
        "{strings:?}"
    );
    assert!(document.unread.is_empty(), "{:?}", document.unread);
}

#[test]
fn a_braces_view_and_a_php_view_name_their_classes_around_their_tags() {
    let braces = r#"<p class="a {{ b }} c">{% if x %}<i class="d"></i>{% endif %}</p>"#;
    let named: Vec<_> = uses(&read_as("a.njk", braces), braces)
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert_eq!(named, ["class a", "dynamic class *", "class c", "class d"]);
    let php = r#"<p class="a <?= $b ?>"><?php foo(); ?><i class="d"></i></p>"#;
    let named: Vec<_> = uses(&read_as("a.php", php), php)
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert_eq!(named, ["class a", "dynamic class *", "class d"]);
}

#[test]
fn a_script_or_a_stylesheet_dialect_is_one_string_where_a_name_may_hide() {
    for path in [
        "app/helpers/a.rb",
        "a.py",
        "a.scss",
        "a.less",
        "a.mdx",
        "a.haml",
        "a.php.slim",
    ] {
        let source = "color: var(--brand); 😀 shake";
        let document = read_as(path, source);
        assert_eq!(document.strings.len(), 1, "{path}");
        assert_eq!(document.strings[0], 0..source.len(), "{path}");
        assert!(
            document.links.is_empty() && document.unread.is_empty(),
            "{path}"
        );
    }
}

#[test]
fn an_html_attribute_that_no_link_reads_is_kept_as_a_string() {
    let source = r#"<div style="color: var(--x)" class="a" onclick="go('b')"></div>"#;
    let document = Format::HTML.parse(source).expect("HTML");
    let strings: Vec<_> = document
        .strings
        .iter()
        .map(|at| &source[at.clone()])
        .collect();
    assert_eq!(strings, ["color: var(--x)", "go('b')"]);
}
