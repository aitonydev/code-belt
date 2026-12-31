//! A decimal-text range for JSON Schema, which has no integer parser for string instances.
//! Effect Schema uses the very same expression. Rust's integer parser remains authoritative.

pub(crate) fn pattern(maximum: &str, negative: &str) -> String {
    let positive = below(maximum);
    let negative = (negative != "0")
        .then_some(negative)
        .map_or_else(String::new, |limit| format!("|-({})", below(limit)));
    // `$` alone also matches before a final newline in JavaScript. The final assertion requires
    // the actual end, and zero occurs only on the unsigned side, so -0 is never canonical.
    format!("^(?:0|{positive}{negative})(?![\\s\\S])")
}

/// Positive, canonical digit strings no larger than `maximum` (which is a native limit).
fn below(maximum: &str) -> String {
    let mut alternatives = vec![maximum.to_owned()];
    if maximum.len() > 1 {
        alternatives.push(format!("[1-9][0-9]{{0,{}}}", maximum.len() - 2));
    }
    alternatives.extend(maximum.bytes().enumerate().filter_map(|(at, digit)| {
        let first = if at == 0 { b'1' } else { b'0' };
        let last = digit.checked_sub(1).filter(|last| *last >= first)?;
        let prefix = maximum.get(..at)?;
        Some(format!(
            "{prefix}[{}-{}][0-9]{{{}}}",
            char::from(first),
            char::from(last),
            maximum.len() - at - 1
        ))
    }));
    alternatives.join("|")
}
