//! A key inventory for negative JSON lookups. Serde decodes keys and
//! validates the entire input. Only the syntax reader can supply a span.

use std::collections::HashSet;
use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};

use super::FORMAT_DEPTH;

pub(crate) fn json_keys(source: &str, limit: usize) -> Option<HashSet<String>> {
    let mut reader = serde_json::Deserializer::from_str(source);
    let mut names = HashSet::new();
    Keys { names: &mut names, depth: 0, limit }
        .deserialize(&mut reader)
        .ok()?;
    reader.end().ok()?;
    Some(names)
}

struct Keys<'a> {
    names: &'a mut HashSet<String>,
    depth: u32,
    limit: usize,
}

impl<'de> DeserializeSeed<'de> for Keys<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<(), D::Error> {
        // A tree path adds an object and a pair per level. Leave room
        // for the document, string and escape nodes at its deepest key.
        if self.depth * 2 + 4 > FORMAT_DEPTH {
            return Err(D::Error::custom("requires syntax depth check"));
        }
        reader.deserialize_any(self)
    }
}

impl Keys<'_> {
    const fn child(&mut self) -> Keys<'_> {
        Keys { names: self.names, depth: self.depth + 1, limit: self.limit }
    }
}

impl<'de> Visitor<'de> for Keys<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_map<M: MapAccess<'de>>(mut self, mut map: M) -> Result<(), M::Error> {
        let mut seen = HashSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !self.names.contains(&key) {
                self.names.insert(key.clone());
            }
            if self.names.len() > self.limit || !seen.insert(key) {
                return Err(M::Error::custom("requires full JSON key validation"));
            }
            map.next_value_seed(self.child())?;
        }
        Ok(())
    }

    fn visit_seq<S: SeqAccess<'de>>(mut self, mut seq: S) -> Result<(), S::Error> {
        while seq.next_element_seed(self.child())?.is_some() {}
        Ok(())
    }

    fn visit_bool<E: Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: Error>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E: Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
}

#[test]
fn a_partial_inventory_is_never_reused() {
    let source = r#"[{"row":1},{"row":2,"last":3}]"#;
    assert!(json_keys(source, 1).is_none());
    assert_eq!(
        json_keys(source, 2).unwrap(),
        HashSet::from(["row".to_owned(), "last".to_owned()])
    );
}
