//! Whether a file could spell a name: a reference in a language that Code Belt does not read names
//! its target through the target's characters, written out or made by an escape. A name built
//! from strings or a computed property is a declared limit of every answer, not a gap.

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::path::Path;

/// Whether `text` could spell one of `names` as a whole word, literally or through its escapes.
/// A shell script also passes over its leading comments, and a component or MDX file over the
/// parts that hold no code.
pub(crate) fn may_spell<'a>(path: &Path, text: &str, mut names: impl Iterator<Item = &'a str>) -> bool {
    let text = &*code_of(path, text);
    let shell = super::language::of(path) == Some(code_contract::LanguageName::Bash);
    let decoded = (text.contains('\\') || text.contains("&#")).then(|| unescaped(text));
    names.any(|name| {
        if shell {
            return super::bash::may_name(text, name);
        }
        name.is_empty()
            || has_word(text, name)
            || decoded
                .as_deref()
                .is_some_and(|decoded| has_word(decoded, name))
    })
}

/// The text of a file with the parts that hold no code blanked, at their byte offsets: the prose,
/// fenced code and code spans of an MDX file, and the styles of a Vue, Svelte or Astro file. Any
/// other file is kept whole.
pub(crate) fn code_of<'t>(path: &Path, text: &'t str) -> Cow<'t, str> {
    if path.extension().is_some_and(|extension| extension == "mdx") {
        return Cow::Owned(mdx_code(text));
    }
    super::vue_script::without_styles(path, text)
}

/// The code of an MDX file. MDX evaluates only its import and export statements (a line that
/// starts with `import` or `export`, to the next blank line), its JSX tags from `<` to `>` and its
/// expressions in braces; a tag or an expression may span lines. Prose, fenced code and code spans
/// are text, so a sample of code in a fence names nothing. A string inside a tag or an expression
/// is kept whole.
fn mdx_code(text: &str) -> String {
    let mut scan = Mdx::default();
    let mut code = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        scan.line(line, &mut code);
    }
    code
}

/// Where an MDX scan is.
#[derive(Default)]
struct Mdx {
    /// The marker of the fenced block the scan is in.
    fence: Option<&'static str>,
    /// Inside an import or export statement.
    statement: bool,
    /// The opener of each tag (`<`) and expression (`{`) the scan is in, innermost last.
    open: Vec<char>,
    /// The quote of the string the scan is in, inside a tag or an expression.
    quote: Option<char>,
    /// Inside a code span of prose.
    span: bool,
}

impl Mdx {
    fn line(&mut self, line: &str, code: &mut String) {
        let whole = self
            .open
            .is_empty()
            .then(|| self.block(line.trim_start()))
            .flatten();
        for (at, character) in line.char_indices() {
            let next = line[at + character.len_utf8()..].chars().next();
            if character == '\n' || whole.unwrap_or_else(|| self.step(character, next)) {
                code.push(character);
            } else {
                code.extend(std::iter::repeat_n(' ', character.len_utf8()));
            }
        }
    }

    /// Whether a whole line is code, for a line of a fence or a statement; `None` for any other.
    fn block(&mut self, line: &str) -> Option<bool> {
        if let Some(marker) = self.fence {
            self.fence = (!line.starts_with(marker)).then_some(marker);
            return Some(false);
        }
        if let Some(marker) = ["```", "~~~"]
            .into_iter()
            .find(|marker| line.starts_with(marker))
        {
            self.fence = Some(marker);
            return Some(false);
        }
        self.statement =
            self.statement && !line.trim().is_empty() || line.starts_with("import ") || line.starts_with("export ");
        self.statement.then_some(true)
    }

    /// Whether one character outside every statement and fence is code.
    fn step(&mut self, character: char, next: Option<char>) -> bool {
        if !self.open.is_empty() {
            self.inside(character, next);
            return true;
        }
        self.span ^= character == '`';
        let opens = !self.span && opens(character, next);
        if opens {
            self.open.push(character);
        }
        opens
    }

    fn inside(&mut self, character: char, next: Option<char>) {
        if let Some(quote) = self.quote {
            self.quote = (character != quote).then_some(quote);
            return;
        }
        if matches!(
            (self.open.last(), character),
            (Some('{'), '}') | (Some('<'), '>')
        ) {
            self.open.pop();
        } else if matches!(character, '"' | '\'' | '`') {
            self.quote = Some(character);
        } else if opens(character, next) {
            self.open.push(character);
        }
    }
}

/// Whether a character opens an expression (`{`) or a JSX tag (`<` before a name, a closing tag
/// or a fragment).
fn opens(character: char, next: Option<char>) -> bool {
    character == '{' || character == '<' && next.is_some_and(starts_tag)
}

/// Whether the character after a `<` starts a JSX tag: a name, a closing tag or a fragment.
fn starts_tag(next: char) -> bool {
    next.is_alphabetic() || next == '/' || next == '>'
}

/// Whether `text` holds `name` with no identifier character on either side.
pub(crate) fn has_word(text: &str, name: &str) -> bool {
    words(text, name).next().is_some()
}

/// The byte offsets at which `text` holds `name` with no identifier character on either side.
pub(crate) fn words<'t>(text: &'t str, name: &'t str) -> impl Iterator<Item = usize> + 't {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(name)
        .map(|(start, _)| start)
        .filter(move |&start| !text[..start].ends_with(word) && !text[start + name.len()..].starts_with(word))
}

/// The text that `source`'s escapes could make: a backslash-newline joins two lines, `\x`,
/// `\u`, `\u{…}`, `\U` and octal escapes decode as shells, scripts and templates read them, any
/// other escaped character stands for itself, and a numeric character reference (`&#102;`,
/// `&#x66;`) decodes as markup reads it.
pub(crate) fn unescaped(source: &str) -> String {
    let mut text = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find(['\\', '&']) {
        text.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let (decoded, used) = if rest[at..].starts_with('\\') {
            escape(after)
        } else {
            reference(after)
        };
        text.extend(decoded);
        rest = &after[used..];
    }
    text.push_str(rest);
    text
}

/// The character that the escape at the start of `after` makes, and the bytes it used.
fn escape(after: &str) -> (Option<char>, usize) {
    let Some(first) = after.chars().next() else {
        return (None, 0);
    };
    if first == '\n' {
        return (None, 1);
    }
    if let Some((decoded, used)) = braced(after) {
        return (Some(decoded), used);
    }
    let Some((radix, skip, most)) = numeric(first) else {
        return (Some(first), first.len_utf8());
    };
    let digits = after[skip..]
        .chars()
        .take(most)
        .take_while(|c| c.is_digit(radix))
        .count();
    u32::from_str_radix(&after[skip..skip + digits], radix)
        .ok()
        .and_then(char::from_u32)
        .map_or((Some(first), 1), |decoded| (Some(decoded), skip + digits))
}

/// The radix, the letters to skip and the most digits of a numeric escape that starts with
/// `first`.
const fn numeric(first: char) -> Option<(u32, usize, usize)> {
    match first {
        'x' => Some((16, 1, 2)),
        'u' => Some((16, 1, 4)),
        'U' => Some((16, 1, 8)),
        '0'..='7' => Some((8, 0, 3)),
        _ => None,
    }
}

/// A `\u{…}` escape of JavaScript and Rust at the start of `after`, and the bytes it used.
fn braced(after: &str) -> Option<(char, usize)> {
    let digits = after.strip_prefix("u{")?;
    let count = digits.chars().take_while(char::is_ascii_hexdigit).count();
    digits[count..].starts_with('}').then_some(())?;
    let decoded = u32::from_str_radix(&digits[..count], 16)
        .ok()
        .and_then(char::from_u32)?;
    Some((decoded, count + 3))
}

/// The character that a numeric character reference after an `&` makes, and the bytes it used.
/// Any other `&` stands for itself.
fn reference(after: &str) -> (Option<char>, usize) {
    let literal = (Some('&'), 0);
    let Some(number) = after.strip_prefix('#') else {
        return literal;
    };
    let (radix, digits) = number
        .strip_prefix(['x', 'X'])
        .map_or((10, number), |hex| (16, hex));
    let count = digits.chars().take_while(|c| c.is_digit(radix)).count();
    let used = after.len() - digits.len() + count;
    let terminated = usize::from(digits[count..].starts_with(';'));
    u32::from_str_radix(&digits[..count], radix)
        .ok()
        .and_then(char::from_u32)
        .map_or(literal, |decoded| (Some(decoded), used + terminated))
}
