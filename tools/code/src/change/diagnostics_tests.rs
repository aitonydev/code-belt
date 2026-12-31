use super::summary;

#[test]
fn typescript_errors_are_counted_by_code_and_by_file() {
    let printed = "src/a.ts(3,5): error TS2304: Cannot find name 'v'.\n\
                   src/a.ts(9,1): error TS2304: Cannot find name 'v'.\n\
                   src/b.ts(1,1): error TS2322: Type mismatch.\n";
    assert_eq!(
        summary(printed).as_deref(),
        Some("3 errors in 2 files: TS2304 ×2, TS2322 ×1")
    );
}

#[test]
fn rust_errors_are_counted_by_code_and_file_and_one_without_a_code_is_counted_too() {
    let printed = "src/lib.rs:3:5: error[E0425]: cannot find value `x`\nsrc/a.rs:9:1: error[E0425]: again\nsrc/a.rs:4:17: error: no rules expected `1`\nerror: could not compile `c` (lib) due to 3 previous errors\n";
    assert_eq!(
        summary(printed).as_deref(),
        Some("3 errors in 2 files: E0425 ×2, rustc ×1")
    );
    assert_eq!(
        super::key("src/a.rs:40:17: error: no rules expected `1`").as_deref(),
        Some("src/a.rs: error: no rules expected `1`")
    );
}

#[test]
fn output_with_no_diagnostic_has_no_summary() {
    assert_eq!(summary("Finished\nsomething else\n"), None);
}

#[test]
fn only_the_most_frequent_codes_are_named() {
    let lines: Vec<String> = (1..=10)
        .map(|code| format!("a.ts(1,1): error TS{}: x", 1000 + code))
        .collect();
    let printed = lines.join("\n");
    let named = summary(&printed).expect("a summary");
    assert!(named.ends_with("and 2 more codes"), "{named}");
}

#[test]
fn go_errors_are_counted_by_file_and_keyed_without_their_place() {
    let printed = "# github.com/go-chi/chi/v5\n./mux.go:282:15: undefined: NewRouter\n./chi.go:9:2: undefined: NewRouter\nFAIL\tgithub.com/go-chi/chi/v5 [build failed]\n";
    assert_eq!(
        summary(printed).as_deref(),
        Some("2 errors in 2 files: go ×2")
    );
    assert_eq!(
        super::key("./mux.go:282:15: undefined: NewRouter").as_deref(),
        Some("./mux.go: undefined: NewRouter")
    );
    assert_eq!(
        super::key("FAIL\tgithub.com/go-chi/chi/v5 [build failed]"),
        None
    );
}

#[test]
fn basedpyright_errors_are_counted_by_rule_and_its_warnings_are_not_errors() {
    let printed = "/p/src/a.py\n  /p/src/a.py:124:12 - error: \"merge\" is not defined (reportUndefinedVariable)\n  /p/src/b.py:3:1 - error: Import \"x\" could not be resolved (reportMissingImports)\n  /p/src/b.py:4:1 - warning: Unused (reportUnusedImport)\n2 errors, 1 warning, 0 notes\n";
    assert_eq!(
        summary(printed).as_deref(),
        Some("2 errors in 2 files: reportMissingImports ×1, reportUndefinedVariable ×1")
    );
    assert_eq!(
        super::key("  /p/src/a.py:9:1 - error: \"merge\" is not defined (reportUndefinedVariable)").as_deref(),
        Some("/p/src/a.py - error: \"merge\" is not defined (reportUndefinedVariable)")
    );
    assert_eq!(
        super::key("  /p/src/b.py:4:1 - warning: Unused (reportUnusedImport)"),
        None
    );
}

#[test]
fn maven_and_javac_errors_are_keyed_without_their_place() {
    let maven = "[ERROR] COMPILATION ERROR : \n[ERROR] /p/src/A.java:[12,5] cannot find symbol\n  symbol:   method go()\n[ERROR] /p/src/B.java:[3,1] cannot find symbol\n[ERROR] Failed to execute goal org.apache.maven.plugins:maven-compiler-plugin:3.13.0:compile\n";
    assert_eq!(
        summary(maven).as_deref(),
        Some("2 errors in 2 files: javac ×2")
    );
    assert_eq!(
        super::key("[ERROR] /p/src/A.java:[40,9] cannot find symbol").as_deref(),
        Some("/p/src/A.java cannot find symbol")
    );
    assert_eq!(
        super::key("/p/src/A.java:12: error: cannot find symbol").as_deref(),
        Some("/p/src/A.java: error: cannot find symbol")
    );
    assert_eq!(
        super::key("/p/src/A.java:12: warning: [deprecation] go()"),
        None
    );
    assert_eq!(
        super::key("[ERROR] Failed to execute goal org.x:y:1.0:compile"),
        None
    );
}

#[test]
fn astro_check_errors_are_counted_by_code_and_its_hints_are_not_errors() {
    let printed = "src/components/Header.astro:11:10 - error ts(2724): '\"@/utils/withBase\"' has no exported member named 'stripBasx'.\n\
                   src/utils/a.ts:3:1 - error ts(2304): Cannot find name 'x'.\n\
                   src/components/Card.astro:2:1 - hint ts(6133): 'y' is declared but never read.\n\
                   - 2 errors\n";
    assert_eq!(
        summary(printed).as_deref(),
        Some("2 errors in 2 files: TS2304 ×1, TS2724 ×1")
    );
}
