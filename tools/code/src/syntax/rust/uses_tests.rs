use super::uses;

/// One path as the test states it: its segments, local name, glob flag and source.
type Read = (String, Option<String>, bool, Option<(String, String)>);

/// Each path of the one `use` in `source`.
fn read(source: &str) -> Vec<Read> {
    let tree = crate::syntax::rust::parse(source).expect("a Rust tree");
    let declaration = tree.root_node().named_child(0).expect("a use declaration");
    let argument = declaration
        .child_by_field_name("argument")
        .expect("its tree");
    uses(argument, source)
        .into_iter()
        .map(|path| {
            let source = path
                .source()
                .map(|(module, item)| (module, item.to_owned()));
            (path.path.join("::"), path.local, path.glob, source)
        })
        .collect()
}

#[test]
fn a_use_tree_gives_each_path_with_the_name_it_binds_and_where_it_comes_from() {
    let named = |module: &str, item: &str| Some((module.to_owned(), item.to_owned()));
    assert_eq!(
        read("pub use crate::a::{self, b as c, d::*, r#e, f::{g}};\n"),
        [
            (
                "crate::a::self".to_owned(),
                Some("a".to_owned()),
                false,
                named("crate", "a")
            ),
            (
                "crate::a::b".to_owned(),
                Some("c".to_owned()),
                false,
                named("crate::a", "b")
            ),
            ("crate::a::d".to_owned(), None, true, None),
            (
                "crate::a::e".to_owned(),
                Some("e".to_owned()),
                false,
                named("crate::a", "e")
            ),
            (
                "crate::a::f::g".to_owned(),
                Some("g".to_owned()),
                false,
                named("crate::a::f", "g")
            ),
        ]
    );
}

#[test]
fn a_single_name_binds_itself_from_no_module() {
    assert_eq!(
        read("use name;\n"),
        [(
            "name".to_owned(),
            Some("name".to_owned()),
            false,
            Some((String::new(), "name".to_owned()))
        )]
    );
}
