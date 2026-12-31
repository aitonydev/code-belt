//! The spelling of one format name part in a qualified symbol name.

use std::borrow::Cow;

use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

pub(crate) fn encode(name: &str) -> String {
    if name.is_empty() {
        return "%".to_owned();
    }
    let mut part = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_whitespace() || ch.is_control() || matches!(ch, '.' | '%') {
            part.extend(utf8_percent_encode(
                ch.encode_utf8(&mut [0; 4]),
                NON_ALPHANUMERIC,
            ));
        } else {
            part.push(ch);
        }
    }
    part
}

pub(crate) fn decode(part: &str) -> Option<Cow<'_, str>> {
    if part == "%" {
        return Some(Cow::Borrowed(""));
    }
    let raw = percent_decode_str(part).decode_utf8().ok()?;
    (encode(&raw) == part).then_some(raw)
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};
    use code_contract::SymbolName;

    #[test]
    fn format_name_parts_round_trip() {
        for (raw, part) in [
            ("plain_name", "plain_name"),
            ("a.b", "a%2Eb"),
            ("a b", "a%20b"),
            ("", "%"),
            ("%", "%25"),
            ("a%2Eb", "a%252Eb"),
            ("café🦀", "café🦀"),
            ("a\u{2003}β", "a%E2%80%83β"),
            ("a\0b", "a%00b"),
        ] {
            assert_eq!(encode(raw), part);
            assert!(SymbolName::new(vec![part.to_owned()]).is_ok(), "{part}");
            assert_eq!(decode(&encode(raw)).as_deref(), Some(raw), "{part}");
        }
    }

    #[test]
    fn noncanonical_parts_do_not_alias_format_names() {
        for part in ["", "a.b", "a%2eb", "%41", "%F", "%FF", "a%2Gb", "a b"] {
            assert_eq!(decode(part), None, "{part}");
        }
    }
}
