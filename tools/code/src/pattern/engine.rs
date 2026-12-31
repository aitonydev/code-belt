//! Parsing a file, compiling a pattern and collecting the spans and captures of each match. The
//! matcher works on the tree of the file, so a pattern and a file are compared as syntax.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use crate::Ending;
use ast_grep_config::RuleConfig;
use ast_grep_core::Language;
use ast_grep_core::matcher::PatternNode;
use ast_grep_core::replacer::Replacer;
use ast_grep_core::tree_sitter::StrDoc;
use ast_grep_core::{AstGrep, Node, NodeMatch, Pattern as Compiled};
use code_contract::{ChangeRefusal, Edit, EditRange, Gap, LanguageName, Refusal, WorkspacePath};

use crate::syntax::formats::Format;

use super::grammar::{Grammar, Structure};
use super::place::Places;

pub(crate) type Tree = AstGrep<StrDoc<Structure>>;

/// One match in the bytes of its file: the whole span and each capture that it bound.
pub(crate) struct Hit {
    pub(crate) bytes: Range<usize>,
    pub(crate) captures: Vec<Bound>,
    pub(crate) unmatched_ruby_block: bool,
}

/// A capture that a match bound: its metavariable name and the bytes it covers. A variadic
/// capture covers the stretch from its first node to its last.
pub(crate) struct Bound {
    pub(crate) name: String,
    pub(crate) bytes: Range<usize>,
}

/// The tree of a file, or why there is none. A stylesheet statement that tree-sitter-css cannot
/// read, such as Tailwind's `@plugin "x";`, is blanked to text of the same length before the parse,
/// and its bytes are `unread`: no match is kept there. So is a statement of a program that its
/// grammar misreads. The tree itself holds no error node.
pub(crate) enum Parse {
    Parsed {
        tree: Tree,
        unread: Vec<Range<usize>>,
    },
    Damaged,
}

/// Parses a file. A file that tree-sitter cannot parse, or whose tree still holds an error node
/// without its misread statements, is `Damaged`: a match in a damaged tree could cover the wrong code.
pub(crate) fn parse(text: &str, grammar: Grammar) -> Parse {
    let Some(tree) = tree_of(text, grammar) else {
        return Parse::Damaged;
    };
    if !tree.root().get_inner_node().has_error() {
        return Parse::Parsed { tree, unread: Vec::new() };
    }
    let source = match format_of(grammar) {
        Some(format) => format.readable(text).and_then(Result::ok),
        None => without_misread_statements(&tree),
    };
    source.map_or(Parse::Damaged, |source| repaired(tree, &source))
}

fn tree_of(text: &str, grammar: Grammar) -> Option<Tree> {
    StrDoc::try_new(text, Structure(grammar))
        .ok()
        .map(AstGrep::doc)
}

/// One edit spanning the repairs lets tree-sitter reuse the unaffected
/// prefix and suffix, without a separate parse for every error.
fn repaired(mut tree: Tree, source: &str) -> Parse {
    let unread = changed(tree.source(), source);
    let (Some(first), Some(last)) = (unread.first(), unread.last()) else {
        return Parse::Damaged;
    };
    let range = first.start..last.end;
    let Some(replacement) = source.get(range.clone()) else {
        return Parse::Damaged;
    };
    let edit = ast_grep_core::source::Edit {
        position: range.start,
        deleted_length: range.len(),
        inserted_text: replacement.as_bytes().to_vec(),
    };
    if tree.edit(edit).is_err() || tree.root().get_inner_node().has_error() {
        return Parse::Damaged;
    }
    Parse::Parsed { tree, unread }
}

/// The nodes whose children are statements or members, so that one child can be left out.
const STATEMENT_LISTS: &[&str] = &[
    "program",
    "source_file",
    "module",
    "statement_block",
    "statement_list",
    "block",
    "class_body",
    "declaration_list",
    "body_statement",
];

/// The text of a program with each statement that holds a parse error blanked, line ends kept, or
/// none when no statement of it can be read.
fn without_misread_statements(tree: &Tree) -> Option<String> {
    let mut bytes = tree.source().as_bytes().to_vec();
    let mut pending = vec![tree.root()];
    let damaged = std::iter::from_fn(|| {
        let node = pending.pop()?;
        pending.extend(
            node.children()
                .filter(|child| child.get_inner_node().has_error()),
        );
        Some(node)
    });
    let is_misread = |node: &Node<'_, StrDoc<Structure>>| node.is_error() || node.get_inner_node().is_missing();
    for error in damaged.filter(is_misread) {
        for byte in bytes.get_mut(statement_around(error)?)? {
            if !matches!(byte, b'\n' | b'\r') {
                *byte = b' ';
            }
        }
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|rest| !rest.trim().is_empty())
}

/// The bytes of the smallest statement that holds a node, or none when no list of statements does.
fn statement_around(mut node: Node<'_, StrDoc<Structure>>) -> Option<Range<usize>> {
    loop {
        let parent = node.parent()?;
        if STATEMENT_LISTS.contains(&&*parent.kind()) {
            return Some(node.range());
        }
        node = parent;
    }
}

fn format_of(grammar: Grammar) -> Option<Format> {
    Structure(grammar)
        .language()
        .and_then(Format::from_language)
}

/// The byte ranges where `readable` differs from `text`, two of them joined when only blank text of
/// `readable` lies between.
fn changed(text: &str, readable: &str) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let differing = text
        .bytes()
        .zip(readable.bytes())
        .enumerate()
        .filter(|(_, (before, after))| before != after);
    for (at, _) in differing {
        let blank_between = |last: &Range<usize>| {
            readable
                .as_bytes()
                .get(last.end..at)
                .is_some_and(|between| between.iter().all(u8::is_ascii_whitespace))
        };
        match ranges.last_mut() {
            Some(last) if blank_between(last) => last.end = at + 1,
            _ => ranges.push(at..at + 1),
        }
    }
    ranges
}

/// The words that every match of a pattern spells: its text without metavariables, split at each
/// character that no CSS or SQL name holds. A match's leaves have the pattern's text, so a region
/// that lacks one of these words cannot hold a match.
pub(crate) fn literal_words(pattern: &str) -> Vec<String> {
    pattern
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '$')))
        .filter(|word| !word.is_empty() && !word.starts_with('$'))
        .map(str::to_owned)
        .collect()
}

/// Whether a file that does not parse may hold a match: its text holds every word that a match
/// spells. A word is split at its hyphens here, because outside CSS a hyphen is an operator that
/// the file may write with spaces around it. The answer is yes when the words are not known.
pub(crate) fn may_hold_a_match(text: &str, words: Option<&[String]>) -> bool {
    words.is_none_or(|words| {
        words
            .iter()
            .flat_map(|word| word.split('-'))
            .all(|part| text.contains(part))
    })
}

/// Whether a match touches a region that the grammar does not read, so that it is no match.
pub(crate) fn overlaps_any(unread: &[Range<usize>], hit: &Range<usize>) -> bool {
    unread.iter().any(|region| overlap(region, hit))
}

const fn overlap(region: &Range<usize>, hit: &Range<usize>) -> bool {
    hit.start < region.end && region.start < hit.end
}

/// The gap of each unread region that may hold a match: one that a hit overlaps, or one whose text spells every word of the pattern (any region
/// when the words are not known).
pub(crate) fn unread_gaps(
    file: &WorkspacePath,
    text: &str,
    unread: &[Range<usize>],
    hits: &[Range<usize>],
    words: Option<&[String]>,
    grammar: Grammar,
) -> Vec<Gap> {
    let program = format_of(grammar).map(|format| format.origin().program);
    let reason = program.map_or_else(
        || "the grammar does not read this statement, so the structural matcher does not search it".to_owned(),
        |program| {
            format!(
                "{} {} does not read this statement, so the structural matcher does not search it",
                program.name, program.version
            )
        },
    );
    let spells = |region: &Range<usize>| {
        let held = text
            .get(region.clone())
            .unwrap_or_default()
            .to_ascii_lowercase();
        words.is_none_or(|words| {
            words
                .iter()
                .all(|word| held.contains(&word.to_ascii_lowercase()))
        })
    };
    unread
        .iter()
        .filter(|region| spells(region) || hits.iter().any(|hit| overlap(region, hit)))
        .map(|region| {
            crate::answer::no_verdict(
                file.clone(),
                vec![super::place::position(text, region.start)],
                reason.clone(),
            )
        })
        .collect()
}

/// Whether `after`, a rewrite of `before` in the grammar that a search of `language` reads `file`
/// with, parses, and leaves no statement unread that `before` did not. An unread statement outside
/// the edited window must be one that `before` held; inside it, the edit may change the text of a
/// statement that was already unread, but no more statements are unread than before.
/// A file that is not of the language has no such grammar, so it does not parse.
pub(crate) fn parses_cleanly(language: LanguageName, file: &WorkspacePath, before: &str, after: &str) -> bool {
    let Some(grammar) = Grammar::for_path(language, Path::new(file.as_str())) else {
        return false;
    };
    let unread = |text: &str| match parse(text, grammar) {
        Parse::Parsed { unread, .. } => Some(unread),
        Parse::Damaged => None,
    };
    let Some(new) = unread(after) else {
        return false;
    };
    let Some(old) = unread(before) else {
        return new.is_empty();
    };
    let kept = |region: &Range<usize>| {
        let text = after.get(region.clone()).unwrap_or_default();
        old.iter()
            .any(|known| before.get(known.clone()) == Some(text))
    };
    if format_of(grammar).is_none() {
        return new.iter().all(kept);
    }
    let same = before
        .bytes()
        .zip(after.bytes())
        .take_while(|(left, right)| left == right)
        .count();
    let tail = before
        .bytes()
        .rev()
        .zip(after.bytes().rev())
        .take_while(|(left, right)| left == right)
        .count()
        .min(before.len().min(after.len()) - same);
    // Adjacent unread statements read as one region, so statements are counted by their ends and
    // by the blocks they open.
    let statements = |regions: &[Range<usize>], text: &str| {
        regions
            .iter()
            .map(|region| {
                text.get(region.clone())
                    .unwrap_or_default()
                    .matches([';', '{', '}'])
                    .count()
            })
            .sum::<usize>()
    };
    new.iter()
        .all(|region| kept(region) || region.end > same && region.start < after.len() - tail)
        && statements(&new, after) <= statements(&old, before)
}

/// Compiles a pattern for one grammar. A pattern that the grammar reads as an error, or that does not
/// match its own text, is refused with the matcher's words: a search for it would find nothing, and
/// that must not read as no match.
pub(crate) fn compile(text: &str, selector: Option<&str>, grammar: Grammar) -> Result<Compiled, String> {
    let compiled = match selector {
        Some(kind) => Compiled::contextual(text, kind, Structure(grammar)),
        None => Compiled::try_new(text, Structure(grammar)),
    }
    .map_err(|error| error.to_string())?;
    if compiled.has_error() {
        return Err("the pattern parses with an error node".to_owned());
    }
    let processed = Structure(grammar).pre_process_pattern(text);
    let read = Structure(grammar)
        .in_a_body(&processed)
        .map_or(processed, |(context, _)| context.into());
    let own = AstGrep::doc(StrDoc::try_new(&read, Structure(grammar))?);
    never_matches(&own, &compiled, grammar).map_or(Ok(compiled), Err)
}

/// Why a search for a compiled pattern would find nothing in any file, read from its own tree.
fn never_matches(own: &Tree, compiled: &Compiled, grammar: Grammar) -> Option<String> {
    if own.root().dfs().any(|node| is_unparsed(&node, grammar)) {
        return Some("a part of the pattern does not parse in this language".to_owned());
    }
    if let Some(word) = own
        .root()
        .dfs()
        .find_map(|node| partly_named(&node, grammar))
    {
        return Some(format!(
            "a metavariable stands for a whole name, and `{word}` holds one inside a name; put `$NAME` in place of the whole name"
        ));
    }
    let found = own.root().find_all(compiled).next().is_some();
    (!found).then(|| "the pattern does not match its own text in this language".to_owned())
}

/// Whether this part of a pattern does not parse. A statement written without its `;` stands whole
/// inside one error node at the root, and that one is read. So is a metavariable that stands alone
/// where the grammar has no bare name, as in the block of a stylesheet rule: the matcher takes it for
/// what it stands for. A pair of JSON whose value is a metavariable never parses.
fn is_unparsed(node: &Node<'_, StrDoc<Structure>>, grammar: Grammar) -> bool {
    grammar != Grammar::Json
        && node.is_error()
        && Structure(grammar).extract_meta_var(&node.text()).is_none()
        && node
            .parent()
            .is_some_and(|parent| parent.parent().is_some())
}

/// The kinds of leaf whose text a pattern may hold as it is written, a dollar sign included.
const WRITTEN: [&str; 7] = [
    "string", "comment", "text", "regex", "value", "content", "literal",
];

/// The name in a pattern that holds a metavariable as a part of it, such as `Test$NAME` or Ruby's
/// `:$NAME`. The matcher compares such a name as it is written, so a search for it finds nothing,
/// and that must not read as no match.
fn partly_named(node: &Node<'_, StrDoc<Structure>>, grammar: Grammar) -> Option<String> {
    let language = Structure(grammar);
    let (sign, text) = (language.expando_char(), node.text());
    let names = |(at, _): (usize, char)| text[at + sign.len_utf8()..].starts_with(|next: char| next.is_ascii_uppercase());
    let part = node.is_leaf()
        && !WRITTEN.iter().any(|kind| node.kind().contains(kind))
        && language.extract_meta_var(&text).is_none()
        && text
            .char_indices()
            .filter(|(_, char)| *char == sign)
            .any(names);
    part.then(|| text.replace(sign, "$"))
}

/// Every match of the compiled pattern in the tree, in document order.
pub(crate) fn hits(tree: &Tree, pattern: &Compiled, captures: &[&str]) -> Vec<Hit> {
    let root = tree.root();
    root.find_all(pattern)
        .map(|found| {
            let mut hit = hit_of(&found, captures);
            hit.unmatched_ruby_block =
                tree.lang().0 == Grammar::Ruby && found.kind() == "call" && ruby_block_is_unmatched(&found, pattern);
            hit
        })
        .collect()
}

/// A Ruby call pattern can match a whole call even when it describes only the receiver, method and
/// arguments. Keep that match for reads, and require an explicit block pattern before rewriting it.
fn ruby_block_is_unmatched(found: &Node<'_, StrDoc<Structure>>, pattern: &Compiled) -> bool {
    let Some(block) = found.field("block") else {
        return false;
    };
    let PatternNode::Internal { children, .. } = &pattern.node else {
        return true;
    };
    !children
        .iter()
        .any(|child| matches!(child, PatternNode::Internal { kind_id, .. } if *kind_id == block.kind_id()))
}

fn hit_of(found: &NodeMatch<'_, StrDoc<Structure>>, captures: &[&str]) -> Hit {
    let env = found.get_env();
    let bound = captures
        .iter()
        .filter_map(|name| {
            let bytes = if let Some(node) = env.get_match(name) {
                node.range()
            } else {
                let nodes = env.get_multiple_matches(name);
                let first = nodes.first()?.range();
                let last = nodes.last()?.range();
                first.start..last.end
            };
            Some(Bound { name: (*name).to_owned(), bytes })
        })
        .collect();
    Hit { bytes: found.range(), captures: bound, unmatched_ruby_block: false }
}

/// The matches inside the macro bodies of a Rust tree, and the bytes of each word of the pattern
/// that a body holds where no reading of it as Rust syntax can say whether a match is there.
#[derive(Default)]
pub(crate) struct MacroBodies {
    pub(crate) hits: Vec<Hit>,
    pub(crate) unread: Vec<usize>,
}

type Token<'r> = Node<'r, StrDoc<Structure>>;

/// The Rust a macro body is read as, between its delimiters: the arguments of a call, as `assert!`
/// and `format!` take them, or the statements of a block, as `vec![x; n]` and item macros hold.
const BODY_READINGS: [(&str, &str); 2] = [
    ("fn __code() { __code(", "\n); }"),
    ("fn __code() {", "\n}"),
];

/// How many tokens on each side of a word a window of a body that does not read as Rust may reach.
const WINDOW_REACH: usize = 12;

/// The bracketed groups of tokens that tree-sitter keeps unparsed: a macro body or a part of one,
/// and a repetition `$( .. )*` of a `macro_rules!` body. A matcher of a rule is no code, so it is
/// not read.
const GROUPS: [&str; 2] = ["token_tree", "token_repetition"];

/// The nodes inside a group whose words are text, never code.
const LITERALS: [&str; 3] = ["string_literal", "raw_string_literal", "char_literal"];

const OPENERS: [&str; 3] = ["(", "[", "{"];
const CLOSERS: [&str; 3] = [")", "]", "}"];

/// Whether `node` is code of `group` itself: inside no literal and no group nested in it.
fn owned_by(node: &Token<'_>, group: &Token<'_>) -> bool {
    !node
        .ancestors()
        .take_while(|above| above.node_id() != group.node_id())
        .any(|above| is_group(&above) || LITERALS.contains(&above.kind().as_ref()))
}

/// Every match of the pattern inside the macro bodies of a Rust file. tree-sitter keeps a macro
/// body as tokens, so a body is read again as Rust, and the macro bodies inside that reading in
/// turn. A body that does not read cleanly, such as markup of a declarative macro, is read by its
/// bracketed groups, and each occurrence of the pattern's rarest word in it by the widest window
/// of tokens around it that reads as an expression. An occurrence that no window explains is unread.
pub(crate) fn macro_hits(tree: &Tree, text: &str, pattern: &str, compiled: &Compiled, captures: &[&str]) -> MacroBodies {
    let root = tree.root();
    let groups: BTreeMap<(usize, usize), Token<'_>> = root
        .dfs()
        .filter(is_group)
        .map(|node| ((node.range().start, node.range().end), node))
        .collect();
    let bodies = Bodies { text, words: words_of(pattern), compiled, captures };
    let mut found = MacroBodies::default();
    let mut pending = outermost_groups(&root, |range| range);
    while let Some(range) = pending.pop() {
        match groups.get(&(range.start, range.end)) {
            Some(group) => pending.extend(bodies.read(group, &mut found)),
            None => found.unread.push(range.start),
        }
    }
    found
        .hits
        .sort_by_key(|hit| (hit.bytes.start, hit.bytes.end));
    found
        .hits
        .dedup_by(|later, earlier| later.bytes == earlier.bytes);
    found.unread.sort_unstable();
    found
}

/// The groups of a tree outside other groups, each as its bytes after `shift`.
fn outermost_groups(root: &Token<'_>, shift: impl Fn(Range<usize>) -> Range<usize>) -> Vec<Range<usize>> {
    root.dfs()
        .filter(|node| is_group(node) && node.parent().is_none_or(|parent| !is_group(&parent)))
        .map(|node| shift(node.range()))
        .collect()
}

fn is_group(node: &Token<'_>) -> bool {
    GROUPS.contains(&node.kind().as_ref())
}

/// The identifiers of a pattern outside its metavariables: every match spells each of them.
fn words_of(pattern: &str) -> Vec<&str> {
    pattern
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .filter(|word| !word.is_empty() && !word.starts_with('$') && !word.starts_with(|c: char| c.is_ascii_digit()))
        .collect()
}

struct Bodies<'a> {
    text: &'a str,
    words: Vec<&'a str>,
    compiled: &'a Compiled,
    captures: &'a [&'a str],
}

impl Bodies<'_> {
    /// Reads one bracketed group, and gives the groups to read after it.
    fn read(&self, group: &Token<'_>, found: &mut MacroBodies) -> Vec<Range<usize>> {
        let children: Vec<Token<'_>> = group.children().collect();
        let open = children
            .iter()
            .position(|child| OPENERS.contains(&child.text().as_ref()));
        let close = children
            .iter()
            .rposition(|child| CLOSERS.contains(&child.text().as_ref()));
        let (Some(open), Some(close)) = (
            open,
            close.filter(|close| open.is_some_and(|open| open < *close)),
        ) else {
            found.unread.push(group.range().start);
            return Vec::new();
        };
        let tokens = children.get(open + 1..close).unwrap_or_default();
        let inner =
            children.get(open).map_or(0, |child| child.range().end)..children.get(close).map_or(0, |child| child.range().start);
        if !self
            .words
            .iter()
            .all(|word| self.text[inner.clone()].contains(word))
        {
            return Vec::new();
        }
        if let Some((hits, nested)) = BODY_READINGS
            .iter()
            .find_map(|reading| self.clean_reading(&inner, *reading))
        {
            found.hits.extend(hits);
            return nested;
        }
        self.read_tokens(group, tokens, found);
        tokens
            .iter()
            .filter(|token| is_group(token))
            .map(Node::range)
            .collect()
    }

    /// The matches in `bytes` of the text read as Rust, and the macro bodies of that reading, when
    /// the reading holds no error.
    fn clean_reading(&self, bytes: &Range<usize>, (open, close): (&str, &str)) -> Option<(Vec<Hit>, Vec<Range<usize>>)> {
        let source = format!("{open}{}{close}", &self.text[bytes.clone()]);
        let tree = tree_of(&source, Grammar::Rust)?;
        let root = tree.root();
        if root.get_inner_node().has_error() {
            return None;
        }
        let shift = |range: Range<usize>| range.start - open.len() + bytes.start..range.end - open.len() + bytes.start;
        let inside = open.len()..open.len() + bytes.len();
        let hits = root
            .find_all(self.compiled)
            .filter(|found| inside.start <= found.range().start && found.range().end <= inside.end)
            .map(|found| {
                let hit = hit_of(&found, self.captures);
                let captures = hit
                    .captures
                    .into_iter()
                    .map(|bound| Bound { name: bound.name, bytes: shift(bound.bytes) });
                Hit { bytes: shift(hit.bytes), captures: captures.collect(), unmatched_ruby_block: false }
            })
            .collect();
        Some((hits, outermost_groups(&root, shift)))
    }

    /// Explains each occurrence of the pattern's rarest word that belongs to a group which does
    /// not read as Rust. A pattern with no word leaves the whole group unread, and so does an
    /// occurrence that is not one of the group's own tokens.
    fn read_tokens(&self, group: &Token<'_>, tokens: &[Token<'_>], found: &mut MacroBodies) {
        let spelled = |word: &str| -> Vec<Token<'_>> {
            group
                .dfs()
                .filter(|node| node.is_leaf() && node.text() == word && owned_by(node, group))
                .collect()
        };
        let Some(occurrences) = self
            .words
            .iter()
            .map(|word| spelled(word))
            .min_by_key(Vec::len)
        else {
            found.unread.push(group.range().start);
            return;
        };
        let ranges: Vec<Range<usize>> = tokens.iter().map(Node::range).collect();
        for occurrence in occurrences {
            let at = tokens
                .iter()
                .position(|token| token.node_id() == occurrence.node_id());
            match at.and_then(|at| self.widest_window(&ranges, at)) {
                Some(hits) => found.hits.extend(hits),
                None => found.unread.push(occurrence.range().start),
            }
        }
    }

    /// The matches that cover the token at `at` in the widest window of tokens around it that
    /// reads as an expression, or none when no window shows the token inside a match. A match that
    /// meets an edge where the window stopped only at its reach may be cut short, so it is none too.
    fn widest_window(&self, tokens: &[Range<usize>], at: usize) -> Option<Vec<Hit>> {
        let word = tokens.get(at)?.start;
        let first_reached = at.saturating_sub(WINDOW_REACH);
        let last_reached = tokens.len().saturating_sub(1).min(at + WINDOW_REACH);
        let mut windows: Vec<(usize, usize)> = (first_reached..=at)
            .flat_map(|first| (at..=last_reached).map(move |end| (first, end)))
            .collect();
        windows.sort_by_key(|(first, end)| std::cmp::Reverse(end - first));
        let (bytes, covering) = windows.into_iter().find_map(|(first, end)| {
            let bytes = tokens.get(first)?.start..tokens.get(end)?.end;
            let (hits, _) = self.clean_reading(&bytes, BODY_READINGS[0])?;
            let covering: Vec<Hit> = hits
                .into_iter()
                .filter(|hit| hit.bytes.contains(&word))
                .collect();
            (!covering.is_empty()).then_some((bytes, covering))
        })?;
        let cut_before = first_reached > 0
            && tokens
                .get(first_reached)
                .is_some_and(|token| token.start == bytes.start);
        let cut_after = last_reached + 1 < tokens.len()
            && tokens
                .get(last_reached)
                .is_some_and(|token| token.end == bytes.end);
        let cut = |hit: &Hit| (cut_before && hit.bytes.start == bytes.start) || (cut_after && hit.bytes.end == bytes.end);
        (!covering.iter().any(cut)).then_some(covering)
    }
}

/// The edits of one native rule in one source, with the gap of each part that may hold a match and
/// was not read: an unread region, or the whole source when it does not parse.
#[derive(Default)]
pub(crate) struct NativeEdits {
    pub(crate) edits: Vec<Edit>,
    pub(crate) gaps: Vec<Gap>,
}

pub(crate) fn native_rule_edits(
    rule: &RuleConfig<Structure>,
    file: &WorkspacePath,
    text: &str,
    grammar: Grammar,
    stop: &dyn Fn() -> bool,
) -> Result<NativeEdits, Ending> {
    let words = rule_words(rule);
    let Parse::Parsed { tree, unread } = parse(text, grammar) else {
        let gap =
            may_hold_a_match(text, words.as_deref()).then(|| Gap::UnparsedFile { file: file.clone(), origin: super::origin() });
        return Ok(NativeEdits { edits: Vec::new(), gaps: gap.into_iter().collect() });
    };
    let found: Vec<_> = tree.root().find_all(&rule.matcher).collect();
    let ranges: Vec<Range<usize>> = found.iter().map(|found| found.range()).collect();
    let gaps = unread_gaps(file, text, &unread, &ranges, words.as_deref(), grammar);
    let places = Places::of(file, text);
    let mut edits = Vec::new();
    for found in found
        .iter()
        .filter(|found| !overlaps_any(&unread, &found.range()))
    {
        Ending::check_stop(stop)?;
        edits.extend(native_edit(rule, found, &places)?);
    }
    Ok(NativeEdits { edits, gaps })
}

/// The words of a rule that is one plain pattern and nothing else, or none when the rule may match
/// text that its pattern does not spell.
fn rule_words(rule: &RuleConfig<Structure>) -> Option<Vec<String>> {
    let Ok(serde_json::Value::Object(fields)) = serde_json::to_value(&rule.rule) else {
        return None;
    };
    match (fields.len(), fields.get("pattern")) {
        (1, Some(serde_json::Value::String(pattern))) => Some(literal_words(pattern)),
        _ => None,
    }
}

fn native_edit(
    rule: &RuleConfig<Structure>,
    found: &NodeMatch<'_, StrDoc<Structure>>,
    places: &Places<'_>,
) -> Result<Option<Edit>, Ending> {
    let fix = rule
        .fixer
        .first()
        .ok_or_else(|| native_error("the admitted rule has no fix"))?;
    let range = fix.get_replaced_range(found, &rule.matcher);
    let before = places
        .text
        .get(range.clone())
        .ok_or_else(|| native_error("the fix range is outside its source text"))?;
    let replacement =
        String::from_utf8(fix.generate_replacement(found)).map_err(|_| native_error("the native fix is not UTF-8"))?;
    if before == replacement {
        return Ok(None);
    }
    let span = EditRange::new(
        places.file.clone(),
        places.position(range.start),
        places.position(range.end),
    )
    .map_err(|reason| native_error(&reason))?;
    Ok(Some(Edit { span, new_text: replacement }))
}

fn native_error(reason: &str) -> Ending {
    Refusal::ChangeRefused { why: ChangeRefusal::PatternNotAdmitted { reason: reason.to_owned() } }.into()
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
