//! The utilities of a Tailwind v4 project and the theme variables each one reads, asked of the
//! project's own Tailwind: it owns what a class means at its installed version. `scan.mjs` runs in
//! Code Belt's admitted Node with the workspace as its working folder, loads the design system of the
//! stylesheet that imports `tailwindcss`, scans the project's sources with `@tailwindcss/oxide`
//! and prints one JSON document. Asked about one theme token, it also lists every utility and
//! variant of Tailwind that reads the token, which says what a class built at run time may be. Running it runs the project's own Tailwind plugins, which is the
//! trust that `astro check` and `vue-tsc` already take.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

use code_contract::WorkspacePath;
use serde::Deserialize;

use crate::Ending;
use crate::graph::process;
use crate::session::{NoAnswer, NotStarted};

const SCRIPT: &str = include_str!("tailwind/scan.mjs");
/// Tailwind reads a whole project, so its old-space heap gets room beyond Node's default.
const HEAP_MEGABYTES: &str = "--max-old-space-size=2048";
const NODE_MISSING: &str =
    "Code Belt's Node runtime is not installed: run `cargo run --locked -p ait-release --example code-belt-setup -- code-node`";

/// One utility in a source file: where it stands, and the theme variables it reads.
#[derive(Debug, Deserialize)]
pub(crate) struct Utility {
    pub(crate) file: String,
    /// The UTF-16 unit at which the utility starts, as the scanner counts.
    pub(crate) position: usize,
    pub(crate) candidate: String,
    pub(crate) variables: Vec<String>,
}

/// What the project's Tailwind read.
#[derive(Debug, Deserialize)]
pub(crate) struct Scanned {
    /// The installed version of `tailwindcss`.
    pub(crate) version: String,
    pub(crate) uses: Vec<Utility>,
    /// For each token asked about, the utilities and the variants (`md:`) that read it; absent when
    /// no token was asked about.
    #[serde(default)]
    reaching: Option<BTreeMap<String, Vec<String>>>,
}

impl Scanned {
    /// Whether a class built at run time, of which only the start `prefix` is known, may read
    /// `token`. Without the list of utilities that read the token, any may.
    pub(crate) fn may_build(&self, token: &str, prefix: &str) -> bool {
        self.reaching
            .as_ref()
            .and_then(|reaching| reaching.get(token))
            .is_none_or(|heads| reaches(heads, prefix))
    }
}

/// Whether a class that starts with `prefix` may be among `heads`. Variants in front of the class
/// (`hover:`) are read as variants, which may read a token themselves (`md:` reads a breakpoint);
/// what is left must start a head, or go on from one (`bg-primary/`). An arbitrary value
/// (`bg-[`, `w-(`) may spell any variable, and so may a class with nothing known of it.
fn reaches(heads: &[String], prefix: &str) -> bool {
    let (variants, rest) = split_variants(prefix);
    let rest = rest.strip_prefix('!').unwrap_or(rest);
    variants.iter().any(|variant| {
        variant.contains("--")
            || heads
                .iter()
                .any(|head| head.strip_suffix(':') == Some(*variant))
    }) || rest.is_empty()
        || rest.contains(['[', '('])
        || heads
            .iter()
            .any(|head| head.starts_with(rest) || rest.starts_with(head.as_str()))
}

/// The variants that `prefix` spells in full, and the text after the last of them: `hover:` and
/// `bg-` of `hover:bg-`. A `:` inside brackets belongs to an arbitrary variant.
fn split_variants(prefix: &str) -> (Vec<&str>, &str) {
    let (mut depth, mut from) = (0_usize, 0);
    let mut variants = Vec::new();
    for (at, character) in prefix.char_indices() {
        match character {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => {
                variants.push(&prefix[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    (variants, &prefix[from..])
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Document {
    Unavailable { unavailable: String },
    Read(Scanned),
}

/// The utilities, or why the project's Tailwind could not give them.
pub(crate) enum Scan {
    Read(Scanned),
    Unavailable(String),
}

/// Asks the project's Tailwind, through `entry` (the stylesheet that imports `tailwindcss`), for the
/// utilities of its sources, and with `token` for the utilities that may read that theme token. A question that was stopped is an `Ending`; anything else that stops
/// Tailwind from answering is `Unavailable`, with the reason that a person can act on.
pub(crate) fn scan(root: &Path, entry: &WorkspacePath, tokens: &[String], stop: &dyn Fn() -> bool) -> Result<Scan, Ending> {
    let program = match node_program() {
        Ok(program) => program,
        Err(reason) => return Ok(Scan::Unavailable(reason)),
    };
    let args = [
        "--input-type=module",
        HEAP_MEGABYTES,
        "--eval",
        SCRIPT,
        "--",
        entry.as_str(),
    ]
    .into_iter()
    .chain(tokens.iter().map(String::as_str))
    .map(OsString::from)
    .collect::<Vec<_>>();
    let environment = BTreeMap::from([(
        OsString::from("PATH"),
        std::env::var_os("PATH").unwrap_or_default(),
    )]);
    match process::exit(&program, args, root, environment, stop) {
        Ok(exit) => Ok(read(&exit)),
        Err(NoAnswer::Stopped) => Err(Ending::Cancelled),
        Err(NoAnswer::Failed(_, detail)) => Ok(Scan::Unavailable(format!("Tailwind did not run: {detail}"))),
    }
}

/// The path of Code Belt's admitted Node, or why it cannot run.
pub(super) fn node_program() -> Result<String, String> {
    let node = super::javascript_bundle::node().map_err(|failure| match failure {
        NotStarted::Missing => NODE_MISSING.to_owned(),
        NotStarted::Failed(reason) => reason,
    })?;
    node.to_str()
        .map(str::to_owned)
        .ok_or_else(|| "the path of Code Belt's Node runtime is not text".to_owned())
}

fn read(exit: &process::Exit) -> Scan {
    match serde_json::from_slice::<Document>(&exit.stdout) {
        Ok(Document::Read(scanned)) if exit.success => Scan::Read(scanned),
        Ok(Document::Unavailable { unavailable }) => Scan::Unavailable(unavailable),
        _ => Scan::Unavailable(format!(
            "Tailwind gave no readable answer: {}",
            ait_core::redact::redact(&String::from_utf8_lossy(&exit.stderr))
                .text()
                .trim()
        )),
    }
}

/// The byte offset in `text` of each UTF-16 unit position asked for, or none for a position that
/// is past the end or inside a character.
pub(crate) fn byte_offsets(text: &str, positions: &[usize]) -> BTreeMap<usize, usize> {
    let mut units = 0;
    let mut starts: Vec<(usize, usize)> = text
        .char_indices()
        .map(|(byte, character)| {
            let start = (units, byte);
            units += character.len_utf16();
            start
        })
        .collect();
    starts.push((units, text.len()));
    positions
        .iter()
        .filter_map(|position| {
            let found = starts
                .binary_search_by_key(position, |(units, _)| *units)
                .ok()?;
            Some((*position, starts.get(found)?.1))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{Scanned, byte_offsets};

    fn scanned(heads: &[&str]) -> Scanned {
        Scanned {
            version: "4.1.7".to_owned(),
            uses: Vec::new(),
            reaching: Some(BTreeMap::from([(
                "--color-ring".to_owned(),
                heads.iter().map(|head| (*head).to_owned()).collect(),
            )])),
        }
    }

    const HEADS: [&str; 5] = ["bg-ring", "text-ring", "border-t-ring", "-ring-x", "md:"];

    #[test]
    fn a_class_that_starts_like_a_utility_of_the_token_may_be_one() {
        let ring = scanned(&HEADS);
        for prefix in [
            "bg-",
            "bg-r",
            "bg-ring/",
            "text-",
            "border-",
            "b",
            "-",
            "!bg-",
            "hover:bg-",
            "dark:hover:text-r",
        ] {
            assert!(ring.may_build("--color-ring", prefix), "{prefix}");
        }
    }

    #[test]
    fn a_class_that_starts_like_no_utility_of_the_token_is_none() {
        let ring = scanned(&HEADS);
        for prefix in [
            "is-",
            "w-",
            "bg-primary",
            "hover:flex-",
            "group-hover:w-",
            "data-[state=open]:p-",
        ] {
            assert!(!ring.may_build("--color-ring", prefix), "{prefix}");
        }
    }

    #[test]
    fn a_class_with_no_known_start_or_an_arbitrary_one_may_be_a_utility_of_any_token() {
        let ring = scanned(&HEADS);
        for prefix in [
            "",
            "hover:",
            "sm:",
            "bg-[",
            "w-(",
            "[--x:",
            "min-[var(--ring)]:p-",
            "w-[#",
        ] {
            assert!(ring.may_build("--color-ring", prefix), "{prefix}");
        }
    }

    #[test]
    fn a_variant_that_reads_the_token_makes_every_class_after_it_a_candidate() {
        let ring = scanned(&HEADS);
        assert!(ring.may_build("--color-ring", "md:w-"));
        assert!(ring.may_build("--color-ring", "hover:md:is-"));
        assert!(!ring.may_build("--color-ring", "lg:w-"));
    }

    #[test]
    fn a_scan_that_listed_no_utilities_leaves_every_prefix_a_candidate() {
        let asked_of_none = Scanned { reaching: None, ..scanned(&[]) };
        assert!(asked_of_none.may_build("--color-ring", "is-"));
        assert!(!scanned(&[]).may_build("--color-ring", "is-"));
        assert!(
            scanned(&[]).may_build("--color-other", "is-"),
            "a token the scan was not asked about"
        );
    }

    #[test]
    fn utf16_positions_become_byte_offsets_across_multibyte_and_astral_characters() {
        // "é" is 2 bytes and 1 unit; "🎨" is 4 bytes and 2 units.
        let text = "é🎨 bg-primary";
        let found = byte_offsets(text, &[0, 1, 3, 4, 14, 15, 2]);
        assert_eq!(found.get(&0), Some(&0));
        assert_eq!(found.get(&1), Some(&2));
        assert_eq!(found.get(&3), Some(&6));
        assert_eq!(found.get(&4), Some(&7));
        assert_eq!(found.get(&14), Some(&text.len()));
        assert_eq!(found.get(&15), None);
        assert_eq!(
            found.get(&2),
            None,
            "a position inside an astral character names no byte"
        );
    }
}
