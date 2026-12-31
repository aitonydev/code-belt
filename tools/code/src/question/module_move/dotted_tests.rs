use std::collections::BTreeMap;

use code_contract::{ChangeGap, Gap, WorkspacePath};

use super::{left, places};

#[test]
fn a_dotted_name_is_found_whole_and_not_inside_a_longer_name() {
    let text = "X = 'shop.urls'\ninclude(\"site.shop.urls\")\nY = 'myshop.urls'\nZ = shop.urlsx\n";
    let found: Vec<(u32, u32)> = places(text, "shop.urls")
        .map(|(_, at)| (at.line.get(), at.column.get()))
        .collect();
    assert_eq!(found, [(1, 6), (2, 15)]);
}

#[test]
fn a_module_at_the_root_and_a_file_that_does_not_name_it_leave_no_gap() {
    let path = |text: &str| WorkspacePath::parse(text).expect("a path");
    let none = BTreeMap::new();
    let template = |text: &'static str| move |_: &WorkspacePath| Some(text.to_owned());
    assert_eq!(
        left(
            &template(""),
            &path("urls.py"),
            &none,
            &BTreeMap::new(),
            &[]
        ),
        []
    );
    let unread = [Gap::UnreadLanguage { file: path("page.html"), language: "html".to_owned() }];
    let moved = path("base/filters.py");
    assert_eq!(
        left(
            &template("{% if filters %}{% endif %}"),
            &moved,
            &none,
            &BTreeMap::new(),
            &unread
        ),
        []
    );
    let gaps = left(
        &template("{{ 'base.filters' }}"),
        &moved,
        &none,
        &BTreeMap::new(),
        &unread,
    );
    assert!(
        matches!(
            gaps.as_slice(),
            [ChangeGap::Search { gap: Gap::NoVerdict { .. } }]
        ),
        "{gaps:?}"
    );
    let unreadable = left(
        &|_: &WorkspacePath| None,
        &moved,
        &none,
        &BTreeMap::new(),
        &unread,
    );
    assert_eq!(
        unreadable,
        [ChangeGap::Search { gap: unread[0].clone() }],
        "a file that cannot be read keeps its gap"
    );
}

/// The lines of `file` that name `moved` in a text that code reads, outside the edit of the bytes
/// `edited`.
fn named_lines(moved: &str, file: &str, text: &str, edited: Option<std::ops::Range<usize>>) -> Vec<u32> {
    let path = |text: &str| WorkspacePath::parse(text).expect("a path");
    let candidate = crate::workspace::Candidate {
        text: text.to_owned().into(),
        digest: blake3::hash(text.as_bytes()),
        occurrences: Vec::new(),
        bindings: Vec::new(),
        imports: Vec::new(),
        calls: BTreeMap::new(),
    };
    let edit = edited.map(|at| {
        let place = |offset| crate::pattern::position_of(text, offset);
        let span = code_contract::EditRange::new(path(file), place(at.start), place(at.end)).expect("a span");
        crate::provider::Replacement { span, new_text: String::new() }
    });
    let gaps = left(
        &|_: &WorkspacePath| None,
        &path(moved),
        &BTreeMap::from([(path(file), candidate)]),
        &BTreeMap::from([(path(file), edit.into_iter().collect())]),
        &[],
    );
    gaps.iter()
        .flat_map(|gap| match gap {
            ChangeGap::Search { gap: Gap::NoVerdict { at, .. } } => at.iter().map(|place| place.line.get()),
            other => panic!("a place: {other:?}"),
        })
        .collect()
}

#[test]
fn a_comment_or_docstring_that_names_the_module_leaves_no_gap_and_a_string_in_code_does() {
    let python = "\"\"\"shop.urls holds the routes.\"\"\"\n# see shop.urls\nROUTES = 'shop.urls'\n";
    assert_eq!(
        named_lines("shop/urls.py", "site/settings.py", python, None),
        [3]
    );
    let java = "// see org.shop.Cart\n/** {@link org.shop.Cart} */\nclass Load {\n  String name = \"org.shop.Cart\";\n  String other = \"org.shop.Carton\";\n}\n";
    assert_eq!(
        named_lines("src/org/shop/Cart.java", "src/org/Load.java", java, None),
        [4]
    );
}

#[test]
fn a_place_inside_an_edit_of_several_lines_is_not_left() {
    let text =
        "import a.b.List;\nimport org.hull.Shape;\nimport org.x.Y;\n\nclass User {\n  String name = \"org.hull.Shape\";\n}\n";
    let imports = 0..text.find("\n\nclass").expect("the class");
    assert_eq!(
        named_lines("org/hull/Shape.java", "a/User.java", text, Some(imports)),
        [6]
    );
}
