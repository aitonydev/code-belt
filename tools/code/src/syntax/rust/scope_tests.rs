use super::{Names, Stands, is_standard};

/// What the last `Item` of a text stands for.
fn last(text: &str) -> Option<Stands> {
    let at = text.rfind("Item").expect("the name");
    let (_, stands) = Names::read(text)
        .expect("it parses")
        .at(&(at..at + "Item".len()))?;
    Some(stands)
}

fn path(segments: &[&str]) -> Stands {
    Stands::Path(segments.iter().map(|part| (*part).to_owned()).collect())
}

#[test]
fn a_name_in_a_macro_body_is_the_item_that_its_module_declares_or_imports() {
    let declared = "pub struct Item;\nmacro_rules! made { ($t:ty) => { impl From<$t> for Item {} } }";
    assert_eq!(last(declared), Some(Stands::Item(11)));
    let imported = "use crate::a::{Other, Item};\nmacro_rules! made { () => { Item::new() } }";
    let at = imported.find("Item").expect("the import");
    let from = ["crate", "a", "Item"].map(str::to_owned).to_vec();
    assert_eq!(last(imported), Some(Stands::Import { path: from, at }));
    let nested = "struct Item;\nmod tests { use super::*; macro_rules! made { () => { Item } } }";
    assert_eq!(last(nested), Some(Stands::Item(7)));
}

#[test]
fn a_path_is_read_with_its_first_segment_followed_through_the_imports() {
    let value = "use crate::value::Value;\nmacro_rules! made { () => { Value::Item(1) } }";
    assert_eq!(
        last(value),
        Some(path(&["crate", "value", "Value", "Item"]))
    );
    let of_the_crate = "macro_rules! made { () => { $crate::a::Item } }";
    assert_eq!(last(of_the_crate), Some(path(&["crate", "a", "Item"])));
    assert_eq!(
        last("use text::{Wrap, Item};"),
        Some(path(&["text", "Item"]))
    );
    let held = "use std::collections as held;\n#[cfg(x)]\ntype A = held::btree_map::Item<u8>;";
    let Some(Stands::Path(standard)) = last(held) else {
        panic!("a path");
    };
    assert!(is_standard(&standard));
}

#[test]
fn a_name_that_the_text_does_not_settle_stays_open() {
    for text in [
        "macro_rules! made { () => { Item } }",
        "use a::*;\nmacro_rules! made { () => { Item } }",
        "struct Item;\nmod inner { macro_rules! made { () => { Item } } }",
        "struct Item;\nfn of<Item>() { made!(Item) }",
        "#[cfg(x)]\nuse a::Item;\n#[cfg(y)]\nuse b::Item;\nmacro_rules! made { () => { Item } }",
        "struct Item;\nmacro_rules! made { ($Item:ty) => { $Item } }",
        "struct Item;\nmacro_rules! made { () => { <A as B>::Item } }",
        "struct Item;\nmacro_rules! made { () => { it.Item } }",
    ] {
        assert_eq!(last(text), None, "{text}");
    }
}
