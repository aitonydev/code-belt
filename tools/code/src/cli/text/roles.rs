//! The roles of the files that hold a reference, and the words for each usage of a reference.

use std::collections::BTreeSet;

use ait_cli::count_noun as count;
use code_contract::{FileRole, Gap, Holder, Reference, RefsAnswer, Usage, WorkspacePath};

use super::lines::line;

/// From this many on, list locations and uses without a source excerpt on every line.
pub(super) const COMPACT_FROM: usize = 32;

/// The roles of files, in the order of the text.
pub(crate) const ROLES: [FileRole; 4] = [
    FileRole::Product,
    FileRole::Test,
    FileRole::Generated,
    FileRole::Tooling,
];

/// The word of a role of file, as the text prints it.
pub(crate) const fn role_word(role: FileRole) -> &'static str {
    match role {
        FileRole::Product => "product",
        FileRole::Test => "test",
        FileRole::Generated => "generated",
        FileRole::Tooling => "tooling",
    }
}

/// The references under one heading for each role of file (rule R7). A role with no reference
/// says why: evidence gaps name files of it, or, in one line for all such roles, no examined
/// file of it holds one.
pub(super) fn references_by_role(text: &mut String, answer: &RefsAnswer, gaps: &[Gap]) {
    // With no reference at all, the first line says so, and no group is printed.
    if answer.references.is_empty() {
        return;
    }
    let mut none = Vec::new();
    for role in ROLES {
        let words = role_word(role);
        let held: Vec<&Reference> = answer
            .references
            .iter()
            .filter(|reference| reference.role == role)
            .collect();
        let unchecked = gaps
            .iter()
            .filter(|gap| gap_role(gap) == Some(role))
            .count();
        match (held.is_empty(), unchecked) {
            (true, 0) => none.push(words),
            (true, _) => line(
                text,
                &format!(
                    "references in {words} files: {}",
                    why_none(words, unchecked)
                ),
            ),
            (false, _) => held_in(text, words, &held),
        }
    }
    text.extend((!none.is_empty()).then(|| format!("no reference in {} files\n", none.join(", "))));
}

/// The references of one role: each file once, each holder once under its file with its lines
/// (rules R8 and R9), and every reference with its usage and alias.
fn held_in(text: &mut String, words: &str, held: &[&Reference]) {
    let files: BTreeSet<&WorkspacePath> = held.iter().map(|reference| reference.span.file()).collect();
    line(
        text,
        &format!(
            "references in {words} files: {} in {}",
            held.len(),
            count(files.len(), "file")
        ),
    );
    let compact = held.len() >= COMPACT_FROM;
    if compact {
        line(
            text,
            "locations by holder [first-last line] and usage (--json includes source lines)",
        );
    }
    for file in held.chunk_by(|a, b| a.span.file() == b.span.file()) {
        if let Some(first) = file.first() {
            line(text, &format!("  {}", first.span.file()));
        }
        for group in file.chunk_by(|a, b| a.holder == b.holder) {
            locations(text, group, compact);
        }
    }
}

/// Each group belongs to one declaration or sits outside any declaration.
fn locations(text: &mut String, group: &[&Reference], compact: bool) {
    let holder = group.first().and_then(|r| r.holder.as_ref());
    let place = |r: &&Reference| format!("{}  {}", r.span.start(), usage_words(r));
    if compact {
        let label = holder.map_or_else(String::new, |h| {
            format!("{}[{}-{}]  ", h.name, h.lines.first, h.lines.last)
        });
        let places = group.iter().map(place).collect::<Vec<_>>();
        line(text, &format!("    {label}{}", places.join(", ")));
        return;
    }
    text.extend(holder.map(|h| format!("    {}\n", holder_words(h))));
    let indent = if holder.is_some() { "      " } else { "    " };
    for reference in group {
        let entry = format!(
            "{indent}{}  {}",
            place(reference),
            reference.line_text.as_str().trim()
        );
        line(text, entry.trim_end());
    }
}

/// The holder of a group of references, with its lines.
fn holder_words(holder: &Holder) -> String {
    format!(
        "in {}, lines {}–{}",
        holder.name, holder.lines.first, holder.lines.last
    )
}

/// Why a role of file holds no reference: none of its examined files refers to the symbol, or
/// `unchecked` evidence gaps name files of it.
fn why_none(words: &str, unchecked: usize) -> String {
    let verb = if unchecked == 1 { "names" } else { "name" };
    format!(
        "none found, and {} {verb} {words} files",
        count(unchecked, "evidence gap")
    )
}

/// The role of the file that a gap names.
fn gap_role(gap: &Gap) -> Option<FileRole> {
    gap.location().map(FileRole::of)
}

/// The words for each usage of a reference.
const USAGE_WORDS: [(Usage, &str); 9] = [
    (Usage::Import, "import"),
    (Usage::ImportUnderAnotherName, "import under another name"),
    (Usage::AliasBinding, "alias binding"),
    (Usage::ReExport, "re-export"),
    (Usage::Export, "export"),
    (Usage::Call, "call"),
    (Usage::Construct, "new"),
    (Usage::Type, "type"),
    (Usage::Other, "use"),
];

/// The usage of a reference and the alias that it goes through: `call through build`.
pub(super) fn usage_words(reference: &Reference) -> String {
    let usage = USAGE_WORDS
        .iter()
        .find_map(|(usage, words)| (*usage == reference.usage).then_some(*words))
        .unwrap_or("use");
    match (&reference.alias, reference.usage) {
        (Some(alias), Usage::AliasBinding) => format!("{usage}: {alias}"),
        (Some(alias), _) => format!("{usage} through {alias}"),
        (None, _) => usage.to_owned(),
    }
}
