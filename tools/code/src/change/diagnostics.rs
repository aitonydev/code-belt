//! The summary that heads the printed failure of a check: how many errors, in how many files, and
//! the most frequent codes. A tree that is part way through a migration prints hundreds of lines,
//! and only the end of them is kept, so the count is what shows how far the tree is from passing.

use std::collections::{BTreeMap, BTreeSet};

/// The most codes that the summary names.
const CODES_NAMED: usize = 8;

/// `13 errors in 4 files: TS2304 ×12, TS2322 ×1` from the lines of a TypeScript, Rust, Go, Java or
/// basedpyright check, the Rust and basedpyright ones as `compiler_output` places them, or none when the output holds no diagnostic of a known form.
pub(super) fn summary(printed: &str) -> Option<String> {
    let mut codes: BTreeMap<String, usize> = BTreeMap::new();
    let mut files: BTreeSet<&str> = BTreeSet::new();
    for line in printed.lines() {
        let error = typescript_error(line).or_else(|| placed(line).map(|placed| (Some(placed.file), placed.code)));
        if let Some((file, code)) = error {
            *codes.entry(code).or_default() += 1;
            files.extend(file);
        }
    }
    let errors: usize = codes.values().sum();
    (errors > 0).then(|| words(errors, files.len(), codes))
}

/// Whether the line is an error of the configuration, which belongs to no file. A compiler that
/// prints one has not checked the files, so what it prints says nothing about them.
pub(super) fn is_global(line: &str) -> bool {
    line.starts_with("error TS") && typescript_error(line).is_some()
}

/// The error of a line without its place, so that the same error is the same after an edit moved
/// it: `src/a.ts: Cannot find name 'v'.` for a TypeScript error, the line itself for an error of the
/// configuration, and the line without its row and column for a Cargo, Go or basedpyright error.
pub(super) fn key(line: &str) -> Option<String> {
    if typescript_error(line).is_some() {
        let (place, rest) = typescript_place(line).unwrap_or(("", line));
        let file = file_of(place);
        return Some(if place.is_empty() {
            rest.to_owned()
        } else {
            format!("{file}: {}", without_hint(rest))
        });
    }
    if let Some(placed) = placed(line) {
        return Some(format!("{}{}", placed.file, placed.rest));
    }
    None
}

/// The words of a TypeScript error without its code and its hint. TypeScript hints at a name that is
/// spelled alike, and each hint has a code of its own: once `toBuffer` has another name, `TS2552:
/// Cannot find name 'Buffer'. Did you mean 'toBuffer'?` is printed as TS2591 with another hint.
fn without_hint(rest: &str) -> &str {
    let words = rest.split_once(": ").map_or(rest, |(_, words)| words);
    [" Did you mean ", " Do you need to "]
        .iter()
        .filter_map(|hint| words.find(hint))
        .min()
        .and_then(|at| words.get(..at))
        .unwrap_or(words)
}

/// The summary line: the count, the files when they are known, and the most frequent codes.
fn words(errors: usize, files: usize, codes: BTreeMap<String, usize>) -> String {
    let mut ranked: Vec<(String, usize)> = codes.into_iter().collect();
    ranked.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    let named: Vec<String> = ranked
        .iter()
        .take(CODES_NAMED)
        .map(|(code, count)| format!("{code} ×{count}"))
        .collect();
    let more = match ranked.len().saturating_sub(CODES_NAMED) {
        0 => String::new(),
        rest => format!(", and {rest} more codes"),
    };
    let in_files = match files {
        0 => String::new(),
        count => format!(" in {count} files"),
    };
    format!("{errors} errors{in_files}: {}{more}", named.join(", "))
}

/// `src/a.ts(3,5): error TS2304: Cannot find name 'v'.`, or `src/a.astro:11:10 - error ts(2724): …`
/// of `astro check`: the file and the code. An error of the configuration has no file:
/// `error TS2688: Cannot find type definition file for 'node'.`
fn typescript_error(line: &str) -> Option<(Option<&str>, String)> {
    let (place, rest) = match typescript_place(line) {
        Some((place, rest)) => (Some(place), rest),
        None => (None, line.strip_prefix("error TS")?),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    Some((place.map(file_of), format!("TS{digits}")))
}

/// The place of a TypeScript error and the words from its code on.
fn typescript_place(line: &str) -> Option<(&str, &str)> {
    line.split_once(": error TS")
        .or_else(|| line.split_once(" - error ts("))
}

/// The file of a place: `src/a.ts(3,5)` of tsc, or `src/a.astro:11:10` of `astro check`.
fn file_of(place: &str) -> &str {
    place.split(['(', ':']).next().unwrap_or(place)
}

/// An error that names its file, row and column before its words.
struct Placed<'l> {
    file: &'l str,
    code: String,
    /// The words after the column, with their separator.
    rest: &'l str,
}

/// An error of a check that names its file and place: Cargo, Go, basedpyright or javac.
fn placed(line: &str) -> Option<Placed<'_>> {
    placed_error(line).or_else(|| java_error(line))
}

/// `[ERROR] /p/A.java:[12,5] cannot find symbol` of Maven, or `/p/A.java:12: error: cannot find
/// symbol` of javac under Gradle.
fn java_error(line: &str) -> Option<Placed<'_>> {
    let line = line.trim_start();
    if let Some(maven) = line.strip_prefix("[ERROR] ") {
        let (file, place) = maven.split_once(".java:[")?;
        let (_, rest) = place.split_once(']')?;
        return Some(Placed { file: &maven[..file.len() + 5], code: "javac".to_owned(), rest });
    }
    let (file, place) = line.split_once(".java:")?;
    let rest = place.trim_start_matches(|c: char| c.is_ascii_digit());
    (rest.len() < place.len() && rest.starts_with(": error: ")).then(|| Placed {
        file: &line[..file.len() + 5],
        code: "javac".to_owned(),
        rest,
    })
}

/// `./mux.go:282:15: undefined: NewRouter` of Go, whose errors have no code, or
/// `  /p/a.py:3:5 - error: "x" is not defined (reportUndefinedVariable)` of basedpyright, whose
/// code is its rule. Its warnings and notes are not errors.
fn placed_error(line: &str) -> Option<Placed<'_>> {
    let mut parts = line.trim_start().splitn(3, ':');
    let (file, row, tail) = (parts.next()?, parts.next()?, parts.next()?);
    let rest = tail.trim_start_matches(|c: char| c.is_ascii_digit());
    let numbered = [row, &tail[..tail.len() - rest.len()]]
        .iter()
        .all(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
    let code = match (
        numbered,
        file.rsplit_once('.').map(|(_, extension)| extension),
    ) {
        (true, Some("go")) if rest.starts_with(": ") => "go".to_owned(),
        (true, Some("py" | "pyi")) => rule(rest.strip_prefix(" - error: ")?),
        (true, Some("rs")) => rest
            .strip_prefix(": error[")
            .and_then(|coded| coded.split_once("]: "))
            .map_or_else(
                || rest.starts_with(": error: ").then(|| "rustc".to_owned()),
                |(code, _)| Some(code.to_owned()),
            )?,
        _ => return None,
    };
    Some(Placed { file, code, rest })
}

/// The rule that basedpyright names at the end of an error, in parentheses.
fn rule(words: &str) -> String {
    words
        .strip_suffix(')')
        .and_then(|words| words.rsplit_once('('))
        .map_or_else(|| "basedpyright".to_owned(), |(_, rule)| rule.to_owned())
}

#[cfg(test)]
#[path = "diagnostics_tests.rs"]
mod tests;
