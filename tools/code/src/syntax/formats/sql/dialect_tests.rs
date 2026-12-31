use std::collections::BTreeMap;

use code_contract::WorkspacePath;

use super::{SqlDialect, declared};

/// The dialect that a project of these files declares for `file`.
fn declared_in(files: &[(&str, &str)], file: &str) -> Option<SqlDialect> {
    let files: BTreeMap<&str, &str> = files.iter().copied().collect();
    let read = |path: &WorkspacePath| files.get(path.as_str()).map(|text| (*text).to_owned());
    declared(
        &WorkspacePath::parse(file).expect("a workspace path"),
        &read,
    )
}

#[test]
fn each_tool_declares_its_dialect_in_its_own_configuration() {
    let cases = [
        (
            "drizzle.config.ts",
            "export default defineConfig({\n  dialect: \"postgresql\",\n});\n",
            SqlDialect::Postgres,
        ),
        (
            "drizzle.config.mjs",
            "export default { dialect: 'sqlite' }\n",
            SqlDialect::Sqlite,
        ),
        (
            "prisma/schema.prisma",
            "generator client {\n  provider = \"prisma-client-js\"\n}\ndatasource db {\n  provider = \"mysql\"\n}\n",
            SqlDialect::MySql,
        ),
        (
            "sqlc.yaml",
            "version: \"2\"\nsql:\n  - engine: \"sqlite\"\n",
            SqlDialect::Sqlite,
        ),
        (
            ".sqlfluff",
            "[sqlfluff]\ndialect = postgres\n",
            SqlDialect::Postgres,
        ),
        (
            "config/database.yml",
            "default: &default\n  adapter: mysql2\n",
            SqlDialect::MySql,
        ),
        (
            "supabase/config.toml",
            "project_id = \"x\"\n",
            SqlDialect::Postgres,
        ),
    ];
    for (config, text, expected) in cases {
        assert_eq!(
            declared_in(&[(config, text)], "db/0001_init.sql"),
            Some(expected),
            "{config}"
        );
    }
}

#[test]
fn the_nearest_folder_with_a_declaration_wins() {
    let files = [
        ("drizzle.config.ts", "  dialect: \"postgresql\",\n"),
        ("apps/edge/drizzle.config.ts", "  dialect: \"sqlite\",\n"),
    ];
    assert_eq!(
        declared_in(&files, "apps/edge/drizzle/0001.sql"),
        Some(SqlDialect::Sqlite)
    );
    assert_eq!(
        declared_in(&files, "apps/web/drizzle/0001.sql"),
        Some(SqlDialect::Postgres)
    );
}

#[test]
fn a_folder_whose_configurations_disagree_or_name_an_unknown_database_declares_none() {
    let disagree = [
        ("drizzle.config.ts", "  dialect: \"postgresql\",\n"),
        ("sqlc.yaml", "  - engine: \"mysql\"\n"),
    ];
    assert_eq!(declared_in(&disagree, "q/a.sql"), None);
    let unknown = [("drizzle.config.ts", "  dialect: \"oracle\",\n")];
    assert_eq!(declared_in(&unknown, "q/a.sql"), None);
    assert_eq!(declared_in(&[], "q/a.sql"), None);
}

#[test]
fn a_disagreeing_folder_hides_an_outer_declaration() {
    let files = [
        (".sqlfluff", "dialect = postgres\n"),
        ("svc/drizzle.config.ts", "  dialect: \"postgresql\",\n"),
        ("svc/sqlc.yaml", "  - engine: \"sqlite\"\n"),
    ];
    assert_eq!(declared_in(&files, "svc/a.sql"), None);
}

#[test]
fn dialect_names_are_read_in_any_case() {
    assert_eq!(SqlDialect::named("PostgreSQL"), Some(SqlDialect::Postgres));
    assert_eq!(SqlDialect::named("libsql"), Some(SqlDialect::Sqlite));
    assert_eq!(SqlDialect::named("MariaDB"), Some(SqlDialect::MySql));
    assert_eq!(SqlDialect::named("oracle"), None);
}

#[test]
fn a_key_inside_a_longer_word_is_not_the_key() {
    let files = [(
        "drizzle.config.ts",
        "  sql_dialect: \"mysql\",\n  dialect: \"postgresql\",\n",
    )];
    assert_eq!(declared_in(&files, "a.sql"), Some(SqlDialect::Postgres));
}

#[test]
fn a_key_inside_a_comment_is_not_the_declaration() {
    let cases = [
        (
            "drizzle.config.ts",
            "// dialect: \"mysql\"\nexport default { dialect: \"postgresql\" }\n",
        ),
        (
            "drizzle.config.ts",
            "/* dialect: 'sqlite'\n  dialect: 'mysql' */\nexport default { dialect: \"postgresql\" }\n",
        ),
        (
            ".sqlfluff",
            "# dialect = mysql\n[sqlfluff]\ndialect = postgres\n",
        ),
        (
            "config/database.yml",
            "# adapter: mysql2\ndefault:\n  adapter: postgresql  # not sqlite3\n",
        ),
        (
            "prisma/schema.prisma",
            "// datasource db { provider = \"mysql\" }\ndatasource db {\n  provider = \"postgresql\"\n}\n",
        ),
    ];
    for (config, text) in cases {
        assert_eq!(
            declared_in(&[(config, text)], "db/0001.sql"),
            Some(SqlDialect::Postgres),
            "{config}: {text}"
        );
    }
}

#[test]
fn a_comment_mark_inside_a_quoted_value_is_not_a_comment() {
    let files = [(
        "drizzle.config.ts",
        "const url = \"http://x/#a\"; export default { dialect: \"sqlite\" }\n",
    )];
    assert_eq!(declared_in(&files, "a.sql"), Some(SqlDialect::Sqlite));
}

#[test]
fn a_configuration_whose_only_key_is_commented_declares_none() {
    let files = [(
        "drizzle.config.ts",
        "// dialect: \"postgresql\"\nexport default {}\n",
    )];
    assert_eq!(declared_in(&files, "a.sql"), None);
}
