//! Only rule out a match. A possible hit always takes the full declaration path.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use code_contract::LanguageName;
use quick_cache::{Weighter, sync::Cache};

use super::{Format, Outline, may_declare, spells};
use crate::syntax::formats::{Document, SqlDialect, json_keys, names};
use crate::syntax::recent::ONE_SHARD;

// A plain identifier in a YAML key must be literal or escaped. Mapping errors
// use the same spelling test. JSON must still report unrelated duplicate keys.
fn absent_from_yaml(format: Format, source: &str, wanted: &str) -> bool {
    format.language_name() == LanguageName::Yaml
        && !wanted.is_empty()
        && wanted
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && !may_declare(format, source, wanted)
}

/// How a file is read, and the digest of its text.
pub(super) type Key = (LanguageName, Option<SqlDialect>, blake3::Hash);

/// The bytes of the digests that are kept, for the documents of a few large workspaces. No text and
/// no path is kept.
const KEPT_BYTES: u64 = 32 * 1024 * 1024;

/// The most names of one file whose digests are kept.
const NAMES: usize = 32_768;

/// The names that each document declares. Worktrees of one repository share most of them.
static DECLARED: LazyLock<Cache<Key, Arc<Entry>, DigestBytes>> =
    LazyLock::new(|| Cache::with_weighter(ONE_SHARD, KEPT_BYTES, DigestBytes));

struct Entry {
    digests: Box<[Digest]>,
    partial: bool,
}

/// The first bytes of the digest of a name. Two names that share them cost one more parse.
type Digest = u64;

#[derive(Clone)]
struct DigestBytes;

impl Weighter<Key, Arc<Entry>> for DigestBytes {
    fn weight(&self, _: &Key, entry: &Arc<Entry>) -> u64 {
        u64::try_from(size_of::<(Key, Entry)>() + size_of_val::<[Digest]>(&entry.digests)).unwrap_or(u64::MAX)
    }
}

impl Entry {
    fn may_match(&self, language: LanguageName, source: &str, wanted: &str, last: &str) -> bool {
        // A partial document can answer a negative only if none of its unread
        // regions can spell the query. Duplicate JSON keys affect every query.
        self.partial
            && (language == LanguageName::Json || source.contains('\\') || !source.is_ascii() || spells(source, wanted))
            || self.declares(last)
    }

    fn declares(&self, last: &str) -> bool {
        self.digests.binary_search(&digest(last)).is_ok()
    }
}

/// Whether what is known of a document leaves it open that it declares the name.
pub(super) fn declares(key: &Key, parts: &[String]) -> bool {
    match (DECLARED.get(key), parts.last()) {
        (Some(known), Some(last)) => known.declares(last),
        _ => true,
    }
}

/// The key of a document that may declare the name. `None`: it is known not to.
pub(super) fn candidate(
    (format, sql): (Format, Option<SqlDialect>),
    source: &str,
    wanted: &str,
    parts: &[String],
) -> Option<Key> {
    if absent_from_yaml(format, source, wanted) {
        return None;
    }
    let key = (format.language_name(), sql, blake3::hash(source.as_bytes()));
    let known = DECLARED.get(&key).or_else(|| {
        let entry = (key.0 == LanguageName::Json).then(|| json_entry(source))??;
        DECLARED.insert(key, Arc::clone(&entry));
        Some(entry)
    });
    let (Some(names), Some(last)) = (known, parts.last()) else {
        return Some(key);
    };
    names.may_match(key.0, source, wanted, last).then_some(key)
}

fn json_entry(source: &str) -> Option<Arc<Entry>> {
    let mut digests: Vec<_> = json_keys(source, NAMES)?
        .iter()
        .map(|key| digest(&names::encode(ait_core::redact::redact(key).text())))
        .collect();
    digests.sort_unstable();
    Some(Arc::new(Entry {
        digests: digests.into_boxed_slice(),
        partial: false,
    }))
}

pub(super) fn remember(key: Key, document: &Document, outline: &Outline) {
    let names = outline.walk();
    if let Some(digests) = name_digests(names.iter().map(|(_, item)| item.name.as_str())) {
        DECLARED.insert(
            key,
            Arc::new(Entry { digests, partial: !document.fully_read() }),
        );
    }
}

fn digest(name: &str) -> Digest {
    let mut first = [0; size_of::<Digest>()];
    blake3::Hasher::new()
        .update(name.as_bytes())
        .finalize_xof()
        .fill(&mut first);
    Digest::from_le_bytes(first)
}

// Repeated records can have many fields but a tiny vocabulary. Count
// distinct spellings before hashing, and never keep a truncated set.
fn name_digests<'a>(names: impl Iterator<Item = &'a str>) -> Option<Box<[Digest]>> {
    let mut distinct = HashSet::new();
    for name in names {
        distinct.insert(name);
        if distinct.len() > NAMES {
            return None;
        }
    }
    let mut hashes: Vec<_> = distinct.into_iter().map(digest).collect();
    hashes.sort_unstable();
    Some(hashes.into_boxed_slice())
}

#[test]
fn a_cold_json_miss_proves_absence_only_after_validating_the_entire_mapping() {
    let json = Format::from_language(LanguageName::Json).unwrap();
    let possible = |source: &str, query: &str| candidate((json, None), source, query, &[query.to_owned()]).is_some();
    let repeated = r#"[{"name":"missing","values":[null,true,-1,1.2]},{"name":"next","\u006cid":3}]"#;
    assert!(!possible(repeated, "missing"));
    assert!(possible(repeated, "lid"));
    assert!(possible(r#"{"a":{"lid":1,"\u006cid":2}}"#, "missing"));
    assert!(possible(r#"{"a":true} false"#, "missing"));
    assert!(possible(r#"{"a":"#, "missing"));
    assert!(possible(
        &format!("{}0{}", "[".repeat(68), "]".repeat(68)),
        "missing"
    ));
}

#[test]
fn a_late_name_survives_repeated_fields_but_too_many_distinct_names_disable_reuse() {
    let names = std::iter::repeat_n("field", NAMES + 1).chain(["last"]);
    let kept = name_digests(names).unwrap();
    assert_eq!(kept.len(), 2);
    assert!(kept.binary_search(&digest("last")).is_ok());
    let keys: Vec<_> = (0..=NAMES).map(|n| n.to_string()).collect();
    assert!(name_digests(keys.iter().map(String::as_str)).is_none());
}

#[test]
fn cached_partial_shell_fences_do_not_prove_a_split_name_absent() {
    let text = "```sh\nnee\\\ndle() {\n```\n";
    let parsed = Format::MARKDOWN.parse(text).expect("Markdown");
    assert!(!parsed.fully_read());
    let key = (LanguageName::Markdown, None, blake3::hash(text.as_bytes()));
    remember(key, &parsed, &parsed.outline(text));
    assert_eq!(
        candidate(
            (Format::MARKDOWN, None),
            text,
            "needle",
            &["needle".to_owned()]
        ),
        Some(key)
    );
}
