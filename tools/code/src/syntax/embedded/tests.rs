use code_contract::WorkspacePath;

use code_contract::LanguageName;

use super::{Reading, Region};
use crate::syntax::outline::outline;

fn regions_of(text: &str) -> Vec<Region> {
    let file = WorkspacePath::parse("src/store.ts").expect("a path");
    outline(text, &file).expect("the text parses").regions
}

#[test]
fn a_sql_tag_with_a_declared_dialect_is_a_region_of_the_whole_template_and_is_read() {
    let text = "const q = sql`-- dialect: postgresql\nCREATE TABLE people (id int);`;\n";
    let regions = regions_of(text);
    assert_eq!(regions.len(), 1);
    assert_eq!(
        &text[regions[0].at.clone()],
        "`-- dialect: postgresql\nCREATE TABLE people (id int);`"
    );
    let Reading::Read { unread, .. } = &regions[0].reading else {
        panic!("the SQL of a declared dialect is read");
    };
    assert_eq!(unread.len(), 0);
}

#[test]
fn a_template_after_a_sql_comment_is_read_as_sql_as_a_tag_is() {
    let text = "const q = /* sql */ `-- dialect: postgresql\nCREATE TABLE people (id int);`;\n";
    let regions = regions_of(text);
    assert_eq!(regions.len(), 1);
    assert_eq!(
        &text[regions[0].at.clone()],
        "`-- dialect: postgresql\nCREATE TABLE people (id int);`"
    );
    assert!(matches!(&regions[0].reading, Reading::Read { unread, .. } if unread.is_empty()));
}

#[test]
fn a_template_with_no_sql_mark_and_a_comment_of_another_word_holds_no_region() {
    let plain = "const q = `CREATE TABLE people (id int);`;\n";
    let other = "const q = /* note */ `CREATE TABLE people (id int);`;\n";
    assert!(regions_of(plain).is_empty());
    assert!(regions_of(other).is_empty());
}

#[test]
fn a_sql_template_with_no_declared_dialect_is_an_unread_region_with_its_reason() {
    let text = "const q = sql`CREATE TABLE people (id int);`;\n";
    let regions = regions_of(text);
    assert_eq!(regions.len(), 1);
    assert!(matches!(
        &regions[0].reading,
        Reading::Unread { reason } if reason == "embedded sql not parsed: unknown dialect"
    ));
}

#[test]
fn a_sql_template_with_an_interpolation_is_an_unread_region_with_its_reason() {
    let text = "const q = sql`CREATE TABLE ${name} (id int);`;\n";
    let regions = regions_of(text);
    assert!(matches!(
        &regions[0].reading,
        Reading::Unread { reason }
            if reason == "embedded sql has an interpolation and is not read"
    ));
}

#[test]
fn an_index_without_a_name_inside_an_embedded_template_is_unread_at_its_place() {
    let text = "const q = sql`-- dialect: postgresql\nCREATE TABLE people (id int);\nCREATE INDEX ON people (id);`;\n";
    let regions = regions_of(text);
    let Reading::Read { unread, .. } = &regions[0].reading else {
        panic!("the SQL of a declared dialect is read");
    };
    let spans: Vec<(&str, &str)> = unread
        .iter()
        .map(|gap| (gap.reason.as_str(), &text[gap.at.clone()]))
        .collect();
    assert_eq!(
        spans,
        [(
            "an index without a name is not read",
            "CREATE INDEX ON people (id)"
        )]
    );
}

#[test]
fn a_sql_template_with_an_unknown_dialect_name_says_which_one() {
    let text = "const q = sql`-- dialect: oracle\nCREATE TABLE people (id int);`;\n";
    let regions = regions_of(text);
    assert!(matches!(
        &regions[0].reading,
        Reading::Unread { reason } if reason == "embedded sql not parsed: unknown dialect oracle"
    ));
    let mysql = regions_of("const q = sql`-- dialect: mysql\nCREATE TABLE people (id int);`;\n");
    assert!(matches!(&mysql[0].reading, Reading::Read { .. }));
}

#[test]
fn a_declared_sql_template_places_its_table_and_its_columns_in_the_file() {
    let text = "const q = sql`-- dialect: postgresql\nCREATE TABLE people (id int);`;\n";
    let regions = regions_of(text);
    assert_eq!(regions[0].language, LanguageName::Sql);
    let Reading::Read { items, .. } = &regions[0].reading else {
        panic!("the SQL of a declared dialect is read");
    };
    let tables: Vec<(&str, &str)> = items
        .iter()
        .map(|item| (item.name.as_str(), &text[item.at.clone()]))
        .collect();
    assert_eq!(tables, [("people", "people")]);
    let columns: Vec<(&str, &str)> = items[0]
        .members
        .iter()
        .map(|item| (item.name.as_str(), &text[item.at.clone()]))
        .collect();
    assert_eq!(columns, [("id", "id")]);
}

mod literals {
    use super::super::literals::{holds_word, names_table};
    use super::super::naming;

    #[test]
    fn a_literal_that_is_the_table_or_holds_it_beside_a_sql_keyword_is_a_place() {
        let text = "const t = pgTable(\"activity_logs\", {});\nconst q = `select * from Activity_Logs where id = 1`;\nconst a = activityLogs;\nconst b = \"activity_logs_team_id_fk\";\nconst m = \"activity_logs not found\";\n";
        let found = naming("schema.ts", text, "activity_logs").expect("a script");
        let quoted: Vec<_> = found.iter().map(|at| &text[at.clone()]).collect();
        assert_eq!(
            quoted,
            [
                "\"activity_logs\"",
                "select * from Activity_Logs where id = 1"
            ]
        );
    }

    #[test]
    fn a_name_with_an_upper_case_letter_compares_exactly_and_a_message_names_no_table() {
        assert!(names_table("select * from \"Chat\" where id = 1", "Chat"));
        assert!(!names_table("select * from chat where id = 1", "Chat"));
        assert!(!names_table("Chat not found", "Chat"));
        assert!(names_table("Chat", "Chat"));
    }

    #[test]
    fn a_command_that_is_not_a_query_and_a_qualified_name_still_name_the_table() {
        for content in [
            "COPY users TO STDOUT",
            "LOCK TABLE users IN ACCESS EXCLUSIVE MODE",
            "VACUUM users",
            "GRANT ALL ON users TO bob",
            "public.users",
            "users.team_id",
            "\"public\".\"users\"",
        ] {
            assert!(names_table(content, "users"), "{content}");
        }
        assert!(!names_table("users are not found", "users"));
        assert!(!names_table("users_archive.id", "users"));
    }

    #[test]
    fn a_file_that_is_not_a_script_has_no_literals_to_read() {
        assert_eq!(naming("repo.py", "x = 'teams'", "teams"), None);
        assert!(holds_word("select * from teams;", "teams"));
        assert!(!holds_word("select * from teams_archive;", "teams"));
    }
}

mod project_dialect {
    use code_contract::WorkspacePath;

    use super::super::{Reading, Region};
    use crate::syntax::formats::SqlDialect;
    use crate::syntax::outline::{Outline, outline};

    fn read(text: &str) -> Outline {
        let file = WorkspacePath::parse("store.ts").expect("a path");
        outline(text, &file).expect("the text parses")
    }

    fn tables(region: &Region) -> Vec<&str> {
        match &region.reading {
            Reading::Read { items, .. } => items.iter().map(|item| item.name.as_str()).collect(),
            Reading::Unread { reason } => panic!("{reason}"),
        }
    }

    #[test]
    fn a_template_with_no_dialect_line_is_read_in_the_dialect_of_its_project() {
        let text = "const q = sql`CREATE TABLE people (id int);`;\n";
        let mut outline = read(text);
        assert!(matches!(
            &outline.regions[0].reading,
            Reading::Unread { .. }
        ));
        outline.read_sql_in(text, || Some(SqlDialect::Postgres));
        assert_eq!(tables(&outline.regions[0]), ["people"]);
    }

    #[test]
    fn a_project_without_a_dialect_leaves_the_template_unread_with_its_reason() {
        let text = "const q = sql`CREATE TABLE people (id int);`;\n";
        let mut outline = read(text);
        outline.read_sql_in(text, || None);
        assert!(matches!(
            &outline.regions[0].reading,
            Reading::Unread { reason } if reason == "embedded sql not parsed: unknown dialect"
        ));
    }

    #[test]
    fn a_template_keeps_the_dialect_it_declares_and_one_with_an_interpolation_stays_unread() {
        let text = "const a = sql`-- dialect: sqlite\nCREATE TABLE a (id int);`;\nconst b = sql`CREATE TABLE ${name} (id int);`;\nconst c = sql`-- dialect: oracle\nSELECT 1;`;\n";
        let mut outline = read(text);
        outline.read_sql_in(text, || Some(SqlDialect::Postgres));
        assert_eq!(tables(&outline.regions[0]), ["a"]);
        assert!(matches!(
            &outline.regions[1].reading,
            Reading::Unread { reason } if reason == "embedded sql has an interpolation and is not read"
        ));
        assert!(matches!(
            &outline.regions[2].reading,
            Reading::Unread { reason } if reason == "embedded sql not parsed: unknown dialect oracle"
        ));
    }

    #[test]
    fn the_project_is_not_asked_when_no_template_waits_for_a_dialect() {
        let text = "const a = sql`-- dialect: sqlite\nCREATE TABLE a (id int);`;\n";
        let mut outline = read(text);
        outline.read_sql_in(text, || panic!("no template waits for a dialect"));
    }
}
