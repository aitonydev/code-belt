use code_contract::{FileRole, WorkspacePath};

use super::line::{occurrences_of, printed_line};
use super::occurrence::occurrence_at;
use super::text::{examine, may_export_all};

#[test]
fn incomplete_rust_syntax_does_not_supply_candidate_verdicts() {
    let file = WorkspacePath::parse("src/lib.rs").expect("a Rust path");
    assert!(examine("fn needle(".to_owned(), &file, "needle").is_none());
}

#[test]
fn rust_raw_identifiers_keep_the_spelled_name_as_the_occurrence_span() {
    let file = WorkspacePath::parse("src/lib.rs").expect("a Rust path");
    let source = "fn r#type() {}\nfn call() { r#type(); }\n// type\n";
    let candidate = examine(source.to_owned(), &file, "type").expect("valid Rust");
    let places: Vec<_> = candidate
        .occurrences
        .iter()
        .map(|item| (item.start_byte, item.is_code, item.declares))
        .collect();
    assert_eq!(
        places,
        [(5, true, true), (29, true, false), (42, false, false)]
    );
}

/// A synthetic GitHub token, made at run time so that this file holds no token for the scan.
fn token() -> String {
    format!("ghp_{}", "k3".repeat(18))
}

#[test]
fn a_printed_line_holds_no_credential_on_either_side_and_keeps_the_span() {
    let line = format!("use({}, connect, lin_api_{});", token(), "r8".repeat(20));
    let start = line.find("connect").expect("the span");
    let printed = printed_line(&line, start..start + 7).expect("a line");
    assert_eq!(
        printed.as_str(),
        "use([REDACTED:GITHUB_TOKEN], connect, [REDACTED:LINEAR_KEY]);"
    );
    let clean = "const store = connect();";
    assert_eq!(printed_line(clean, 14..21).expect("a line").as_str(), clean);
}

#[test]
fn a_span_inside_a_credential_never_splits_it_into_halves_that_are_printed() {
    // The name is the user of a URL that carries a password, and a part of a token.
    let password = "q9".repeat(8);
    let line = format!("const db = \"https://admin:{password}@db.internal/app\";");
    let start = line.find("admin").expect("the span");
    let printed = printed_line(&line, start..start + 5).expect("a line");
    assert_eq!(
        printed.as_str(),
        "const db = \"https://[REDACTED:URL_CREDENTIALS]@db.internal/app\";"
    );
    let line = format!("const host = \"https://svc:{password}@host/app\";");
    let start = line.rfind("host").expect("the span");
    let printed = printed_line(&line, start..start + 4).expect("a line");
    assert_eq!(
        printed.as_str(),
        "const host = \"https://[REDACTED:URL_CREDENTIALS]@host/app\";"
    );
    // A long line keeps its window at the credential, and never prints the password.
    let line = format!(
        "{}https://admin:{password}@db/{}",
        " ".repeat(200),
        " ".repeat(200)
    );
    let printed = printed_line(&line, 208..213).expect("a line");
    assert!(
        printed
            .as_str()
            .contains("https://[REDACTED:URL_CREDENTIALS]@db/"),
        "{}",
        printed.as_str()
    );
    assert!(!printed.as_str().contains(&password));
}

#[test]
fn a_window_of_a_long_line_never_cuts_a_key_into_a_fragment_that_is_printed() {
    // 40 characters of token, 105 spaces, the span, 300 spaces. The window keeps 115
    // characters before the span, so cut first it would print the last 10 of the token.
    // Redacted first, the 128 characters before the span are the label and the spaces, and
    // the window starts 13 characters into the label.
    let line = format!("{}{}connect{}", token(), " ".repeat(105), " ".repeat(300));
    let printed = printed_line(&line, 145..152).expect("a line");
    let expected = format!("…HUB_TOKEN]{}connect{}…", " ".repeat(105), " ".repeat(116));
    assert_eq!(printed.as_str(), expected);
}

#[test]
fn the_role_of_a_file_is_a_rule_on_its_path() {
    // The files of the fixture of the approved answer, with the role that the approved
    // answer gives each (scripts/seed.ts is tooling by the same rule as tools/report.ts).
    for (file, role) in [
        ("packages/app/src/main.ts", FileRole::Product),
        ("packages/app/src/legacy.js", FileRole::Product),
        ("packages/core/src/store.test.ts", FileRole::Test),
        (
            "packages/core/src/generated/api.gen.ts",
            FileRole::Generated,
        ),
        ("tools/report.ts", FileRole::Tooling),
        ("scripts/seed.ts", FileRole::Tooling),
        ("packages/app/test/greet.test.ts", FileRole::Test),
        ("vite.config.ts", FileRole::Tooling),
        ("src/tools/helper.ts", FileRole::Product),
    ] {
        let path = WorkspacePath::parse(file).expect("a path");
        assert_eq!(FileRole::of(&path), role, "{file}");
    }
}

#[test]
fn an_occurrence_on_a_line_with_a_lone_carriage_return_is_kept() {
    let found = occurrences_of("// one\rgreet();\r// greet\n", "greet");
    let printed: Vec<_> = found
        .iter()
        .map(|at| (at.position.column.get(), at.line_text.as_str()))
        .collect();
    assert_eq!(printed, [(8, "greet();"), (20, "// greet")]);
}

#[test]
fn an_occurrence_is_a_whole_word_and_has_both_columns_after_a_wide_character() {
    // The emoji is one character and two UTF-16 units; the letter with an accent is one
    // of each and two bytes.
    let text = "const greeted = 1;\nlet é = \"😀\"; greet(1); regreet(); greet$ = greet;\n";
    let found = occurrences_of(text, "greet");
    let places: Vec<(u32, u32, u32, u32)> = found
        .iter()
        .map(|occurrence| {
            (
                occurrence.position.line.get(),
                occurrence.position.column.get(),
                occurrence.end_column.get(),
                occurrence.utf16_column,
            )
        })
        .collect();
    // Line 2: `greet(1)` starts at character 14. Thirteen characters stand before it, and
    // one of them is two units, so it starts at unit 14 from 0. The last `greet` starts at
    // character 44. `greeted`, `regreet` and `greet$` are other words.
    assert_eq!(places, [(2, 14, 19, 14), (2, 44, 49, 44)]);
    for occurrence in &found {
        assert_eq!(&text[occurrence.start_byte..occurrence.end_byte], "greet");
        // The same place, found from its bytes alone, has the same columns.
        let again =
            occurrence_at(text, occurrence.start_byte, occurrence.end_byte).expect("the bytes are a stretch of one line");
        assert_eq!(again.position, occurrence.position);
        assert_eq!(again.end_column, occurrence.end_column);
        assert_eq!(again.utf16_column, occurrence.utf16_column);
        assert_eq!(again.line_text, occurrence.line_text);
    }
}

#[test]
fn a_stretch_that_is_not_inside_the_text_is_refused() {
    assert!(occurrence_at("greet", 2, 9).is_err());
    assert!(occurrence_at("é", 1, 2).is_err());
}

#[test]
fn only_an_export_star_statement_can_re_export_an_unspelled_name() {
    assert!(may_export_all("export * from './notification';\n"));
    assert!(may_export_all("export\n  * as rxjs from './index';\n"));
    assert!(!may_export_all(
        "/* tslint:disable */\nexport const {$ doc.serviceName $} = {$ doc.value | json $};\n"
    ));
    assert!(!may_export_all("export const area = width * height;\n"));
}

#[test]
fn a_changed_or_removed_input_precedes_an_added_file_in_the_refusal() {
    use super::view::{differences, require_same};
    use code_contract::Refusal;
    let path = |s| WorkspacePath::parse(s).expect("workspace path");
    let a = path("a.ts");
    let b = path("b.ts");
    let c = path("c.ts");
    let before = super::Digests::from([
        (b.clone(), blake3::hash(b"old")),
        (c.clone(), blake3::hash(b"removed")),
    ]);
    let after = super::Digests::from([
        (a.clone(), blake3::hash(b"added")),
        (b.clone(), blake3::hash(b"new")),
    ]);
    assert_eq!(
        differences(&before, &after).collect::<Vec<_>>(),
        [&b, &c, &a]
    );
    assert_eq!(
        require_same(&before, &after),
        Err(Refusal::SnapshotChanged { file: b })
    );
    assert!(require_same(&before, &before).is_ok());
}
