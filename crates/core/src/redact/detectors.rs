//! Credential detectors not supplied by leakguard.
//!
//! Word boundaries prevent matching inside longer tokens and rescanning their suffixes.
//! Length ranges intentionally cover more than the documented Anthropic and Linear formats.
//!
//! Infisical client secrets resemble SHA-256 digests, so only named variables identify them.

use leakguard::{Detector, Kind, Match};

/// A letter, a digit, `-` or `_`: a character of a token or of a word around it.
const fn is_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// A credential that is a fixed prefix and a body of some characters.
pub(crate) struct Prefixed {
    label: &'static str,
    prefix: &'static str,
    body: fn(u8) -> bool,
    lengths: std::ops::RangeInclusive<usize>,
}

pub(crate) const ANTHROPIC: Prefixed =
    Prefixed { label: "ANTHROPIC_KEY", prefix: "sk-ant-", body: is_token, lengths: 20..=255 };

pub(crate) const LINEAR: Prefixed =
    Prefixed { label: "LINEAR_KEY", prefix: "lin_api_", body: |byte| byte.is_ascii_alphanumeric(), lengths: 40..=40 };

pub(crate) const LINEAR_OAUTH: Prefixed =
    Prefixed { label: "LINEAR_OAUTH_TOKEN", prefix: "lin_oauth_", body: |byte| byte.is_ascii_hexdigit(), lengths: 32..=128 };

/// A UUID, a dot and 32 hex digits are 69 characters.
pub(crate) const INFISICAL_SERVICE_TOKEN: Prefixed = Prefixed {
    label: "INFISICAL_SECRET",
    prefix: "st.",
    body: |byte| byte.is_ascii_hexdigit() || byte == b'-' || byte == b'.',
    lengths: 69..=255,
};

/// The end of the run of bytes from `from` that pass `test`.
fn run(bytes: &[u8], from: usize, test: impl Fn(u8) -> bool) -> usize {
    bytes
        .get(from..)
        .unwrap_or_default()
        .iter()
        .position(|&byte| !test(byte))
        .map_or(bytes.len(), |length| from + length)
}

/// Whether no word goes on through the byte before `at`, so that a credential can start there.
fn starts_a_word(bytes: &[u8], at: usize) -> bool {
    at.checked_sub(1)
        .is_none_or(|before| ends_a_word(bytes, before))
}

/// Whether the byte at `at` is past the end of a word: the end of the text, or no token byte.
fn ends_a_word(bytes: &[u8], at: usize) -> bool {
    bytes.get(at).is_none_or(|&byte| !is_token(byte))
}

impl Detector for Prefixed {
    fn kind(&self) -> Kind {
        Kind::Custom(self.label)
    }

    fn detect(&self, input: &str, out: &mut Vec<Match>) {
        let bytes = input.as_bytes();
        for (start, _) in input.match_indices(self.prefix) {
            if !starts_a_word(bytes, start) {
                continue;
            }
            let body = start + self.prefix.len();
            let end = run(bytes, body, self.body);
            if self.lengths.contains(&(end - body)) && ends_a_word(bytes, end) {
                out.push(Match::new(self.kind(), start, end));
            }
        }
    }
}

/// The value given to a variable whose name starts `INFISICAL_` and holds `SECRET` or `TOKEN`,
/// such as `INFISICAL_CLIENT_SECRET=…` or `INFISICAL_TOKEN: "…"`. The name stays; the value goes.
pub(crate) struct InfisicalVariable;

impl InfisicalVariable {
    /// The shortest value that is taken for a secret.
    const SHORTEST: usize = 16;

    /// The value after the name that ends at `name_end`: past spaces, quotes and one `=` or `:`.
    fn value(bytes: &[u8], name_end: usize) -> Option<std::ops::Range<usize>> {
        let gap = |byte: u8| matches!(byte, b' ' | b'\t' | b'"' | b'\'');
        let before = run(bytes, name_end, gap);
        if !matches!(bytes.get(before), Some(b'=' | b':')) {
            return None;
        }
        let start = run(bytes, before + 1, gap);
        let end = run(bytes, start, |byte| is_token(byte) || byte == b'.');
        (end - start >= Self::SHORTEST).then_some(start..end)
    }
}

impl Detector for InfisicalVariable {
    fn kind(&self) -> Kind {
        Kind::Custom("INFISICAL_SECRET")
    }

    fn detect(&self, input: &str, out: &mut Vec<Match>) {
        let bytes = input.as_bytes();
        let is_name = |byte: u8| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_';
        let values = input
            .match_indices("INFISICAL_")
            .map(|(start, _)| start)
            .filter(|&start| starts_a_word(bytes, start))
            .map(|start| (start, run(bytes, start, is_name)))
            .filter(|&(start, name_end)| {
                let name = input.get(start..name_end).unwrap_or_default();
                name.contains("SECRET") || name.contains("TOKEN")
            })
            .filter_map(|(_, name_end)| Self::value(bytes, name_end));
        out.extend(values.map(|value| Match::new(self.kind(), value.start, value.end)));
    }
}
