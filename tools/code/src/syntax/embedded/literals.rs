//! Whether the text of a string names a SQL table. Code Belt does not match application SQL (a `sql`
//! template, a query string) to the migration that declares the table, so each such place is a
//! possible use of it that an answer must name. An ORM table call is matched by `orm`.

/// Whether `content` may be the SQL or ORM name of the table: it is the name alone, as an ORM table
/// call writes it, it is one word that holds the name as a qualified name (`public.users`,
/// `users.team_id`), or it holds the name as a whole word beside a SQL keyword. A message such as
/// "Chat not found" names no table. A name with an upper-case letter can only be written quoted, so
/// it compares exactly; any other name compares without case, as unquoted SQL does.
pub(crate) fn names_table(content: &str, name: &str) -> bool {
    let content = content.trim();
    content == name || (holds_word(content, name) && (content.split_whitespace().count() == 1 || holds_keyword(content)))
}

/// Whether `content` holds `name` as a whole word.
pub(crate) fn holds_word(content: &str, name: &str) -> bool {
    let exact = name.bytes().any(|byte| byte.is_ascii_uppercase());
    let (content, name) = if exact {
        (content.to_owned(), name.to_owned())
    } else {
        (content.to_ascii_lowercase(), name.to_ascii_lowercase())
    };
    content.match_indices(&name).any(|(at, found)| {
        let before = at
            .checked_sub(1)
            .and_then(|before| content.as_bytes().get(before));
        !is_word(before.copied()) && !is_word(content.as_bytes().get(at + found.len()).copied())
    })
}

fn is_word(byte: Option<u8>) -> bool {
    byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Whether the text holds a word that begins or joins a SQL statement.
fn holds_keyword(content: &str) -> bool {
    const KEYWORDS: [&str; 24] = [
        "select",
        "insert",
        "update",
        "delete",
        "from",
        "join",
        "into",
        "truncate",
        "alter",
        "create",
        "drop",
        "references",
        "copy",
        "lock",
        "vacuum",
        "analyze",
        "analyse",
        "grant",
        "revoke",
        "comment",
        "merge",
        "explain",
        "cluster",
        "refresh",
    ];
    KEYWORDS.iter().any(|keyword| holds_word(content, keyword))
}
