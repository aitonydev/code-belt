use std::ops::Range;

use code_contract::Gap;

use crate::shown::Text;
use crate::syntax::formats::Document;

/// Whether a region may spell `name`: it does, in any case, or it holds an escape that could.
pub(crate) fn spells(source: &str, name: &str) -> bool {
    source.contains(name)
        || holds_escape(source)
        || (!name.is_empty()
            && source
                .as_bytes()
                .windows(name.len())
                .any(|part| part.eq_ignore_ascii_case(name.as_bytes())))
}

/// Whether text holds an escape that could spell any name: a numeric character reference, a named
/// one that stands for a character of a name or a path, or a percent-encoded byte. A named
/// reference such as `&amp;` or `&middot;` spells no name.
fn holds_escape(source: &str) -> bool {
    const NAME_CHARACTERS: [&str; 6] = ["lowbar", "UnderBar", "period", "sol", "dollar", "fjlig"];
    let reference = |rest: &str| {
        let named = rest
            .get(1..)
            .and_then(|after| after.split(';').next())
            .filter(|_| rest.contains(';'));
        named.is_some_and(|named| {
            let numeric =
                named.len() > 1 && named.starts_with('#') && named[1..].bytes().all(|byte| byte.is_ascii_alphanumeric());
            numeric || NAME_CHARACTERS.contains(&named)
        })
    };
    let percent = |part: &[u8]| matches!(part, [b'%', high, low] if high.is_ascii_hexdigit() && low.is_ascii_hexdigit());
    source
        .match_indices('&')
        .any(|(at, _)| reference(&source[at..]))
        || source.as_bytes().windows(3).any(percent)
}

pub(crate) fn document_gaps(text: &Text<'_>, document: &Document, wanted: Option<&str>) -> Vec<Gap> {
    let within = |at: &Range<usize>| {
        wanted.is_none_or(|wanted| {
            text.source
                .get(at.clone())
                .is_some_and(|source| spells(source, wanted))
        })
    };
    let gap = |at: &Range<usize>, reason: String| {
        crate::answer::no_verdict(
            text.file.clone(),
            text.position(at.start).ok().into_iter().collect(),
            reason,
        )
    };
    let embedded = document
        .unparsed_injections
        .iter()
        .filter(|injection| !injection.is_transcript())
        .filter(
            |injection| match (wanted, text.source.get(injection.at.clone())) {
                (Some(name), Some(source))
                    if crate::syntax::language::of_extension(&injection.language)
                        == Some(code_contract::LanguageName::Bash) =>
                {
                    crate::syntax::bash::may_name(source, name)
                }
                (Some(_), Some(_)) => within(&injection.at),
                _ => injection.hides_declarations(),
            },
        )
        .map(|injection| {
            gap(
                &injection.at,
                format!(
                    "Code Belt could not parse the embedded {} source",
                    injection.language
                ),
            )
        });
    let unread = document
        .unread
        .iter()
        .filter(|construct| within(&construct.at))
        .map(|construct| gap(&construct.at, construct.reason.clone()));
    embedded.chain(unread).collect()
}

#[cfg(test)]
mod tests;
