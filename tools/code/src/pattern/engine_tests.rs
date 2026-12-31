use code_contract::{Gap, LanguageName, WorkspacePath};

use super::{Parse, compile, hits, literal_words, overlaps_any, parse, parses_cleanly, unread_gaps};
use crate::pattern::grammar::Grammar;

const TAILWIND: &str =
    "@reference \"../layout.css\";\n@plugin \"tailwindcss-animate\";\n.ksel .chevron {\n  display: none;\n}\n";

const MIGRATION: &str = "CREATE TABLE \"Note\" (\n    \"id\" TEXT NOT NULL PRIMARY KEY,\n    \"ownerId\" TEXT NOT NULL,\n    CONSTRAINT \"Note_ownerId_fkey\" FOREIGN KEY (\"ownerId\") REFERENCES \"User\" (\"id\") ON DELETE CASCADE ON UPDATE CASCADE\n);\n\nCREATE INDEX \"Note_ownerId_idx\" ON \"Note\"(\"ownerId\");\n";

fn file(path: &str) -> WorkspacePath {
    WorkspacePath::parse(path).expect("a workspace path")
}

type Spans = Vec<(usize, usize)>;

fn spans(ranges: &[std::ops::Range<usize>]) -> Spans {
    ranges
        .iter()
        .map(|range| (range.start, range.end))
        .collect()
}

/// The bytes of each match of `pattern` in `text` and the unread regions of its tree.
fn search(text: &str, pattern: &str, grammar: Grammar) -> (Spans, Spans) {
    let Parse::Parsed { tree, unread } = parse(text, grammar) else {
        panic!("the fixture must be read past its misread statements");
    };
    let compiled = compile(pattern, None, grammar).expect("the pattern compiles");
    let found: Vec<_> = hits(&tree, &compiled, &[])
        .into_iter()
        .map(|hit| hit.bytes)
        .collect();
    (spans(&found), spans(&unread))
}

#[test]
fn a_stylesheet_is_searched_past_the_tailwind_statements_its_grammar_cannot_read() {
    let (found, unread) = search(TAILWIND, "display: none;", Grammar::Css);
    let at = TAILWIND
        .find("display")
        .expect("the fixture holds the declaration");
    assert_eq!(found, [(at, at + "display: none;".len())]);
    assert_eq!(unread, [(0, TAILWIND.find(".ksel").expect("a rule") - 1)]);
}

#[test]
fn a_sql_file_is_searched_past_the_statement_its_grammar_misreads() {
    let pattern = "CREATE INDEX \"Note_ownerId_idx\" ON \"Note\"(\"ownerId\")";
    let (found, unread) = search(MIGRATION, pattern, Grammar::Sql);
    let at = MIGRATION
        .find("CREATE INDEX")
        .expect("the fixture holds the index");
    assert_eq!(found, [(at, at + pattern.len())]);
    assert_eq!(
        unread.len(),
        1,
        "the table with its foreign key is the one unread statement"
    );
}

#[test]
fn a_pattern_spells_its_words_and_not_its_metavariables() {
    assert_eq!(literal_words("color: $V;"), ["color"]);
    assert_eq!(
        literal_words(".ksel .lucide-chevron-down { $$$A }"),
        ["ksel", "lucide-chevron-down"]
    );
    assert_eq!(literal_words("$_ON $$$REST"), Vec::<String>::new());
}

#[test]
fn an_unread_region_is_a_gap_only_when_it_may_hold_a_match() {
    let unread = [0..27, 28..58];
    let words = literal_words("@plugin $X;");
    let outside = 60..74;
    let gaps = unread_gaps(
        &file("app.css"),
        TAILWIND,
        &unread,
        std::slice::from_ref(&outside),
        Some(&words),
        Grammar::Css,
    );
    assert!(matches!(gaps.as_slice(), [Gap::NoVerdict { at, .. }] if at[0].line.get() == 2));
    assert!(!overlaps_any(&unread, &outside));
    let overlapping = 20..30;
    let absent = ["absent".to_owned()];
    let gaps = unread_gaps(
        &file("app.css"),
        TAILWIND,
        &unread,
        std::slice::from_ref(&overlapping),
        Some(&absent),
        Grammar::Css,
    );
    assert_eq!(gaps.len(), 2, "both regions hold part of the dropped match");
    assert!(overlaps_any(&unread, &overlapping));
}

#[test]
fn a_rewrite_parses_cleanly_unless_it_leaves_a_new_statement_unread() {
    let css = file("app.css");
    let kept = TAILWIND.replace("display: none;", "display: none !important;");
    assert!(parses_cleanly(LanguageName::Css, &css, TAILWIND, &kept));
    let broken = format!("{TAILWIND}.open {{\n");
    assert!(!parses_cleanly(LanguageName::Css, &css, TAILWIND, &broken));
}

#[test]
fn an_edit_inside_an_unread_statement_parses_cleanly_while_one_more_unread_statement_does_not() {
    let sql = file("schema.sql");
    let text = "CREATE TABLE \"User\" (\n  \"createdAt\" timestamp DEFAULT now() NOT NULL\n);\n";
    let renamed = text.replace("User", "Person");
    assert!(parses_cleanly(LanguageName::Sql, &sql, text, &renamed));
    let doubled = format!("{renamed}CREATE TABLE \"Pet\" (\n  \"bornAt\" timestamp DEFAULT now() NOT NULL\n);\n");
    assert!(!parses_cleanly(LanguageName::Sql, &sql, text, &doubled));
}

#[test]
fn a_sql_statement_whose_tree_misses_a_token_is_unread() {
    let text = "CREATE TABLE \"User\" (\n  \"createdAt\" timestamp DEFAULT now() NOT NULL\n);\n\nCREATE INDEX \"User_idx\" ON \"User\"(\"createdAt\");\n";
    let pattern = "CREATE INDEX \"User_idx\" ON \"User\"(\"createdAt\")";
    let (found, unread) = search(text, pattern, Grammar::Sql);
    let at = text
        .find("CREATE INDEX")
        .expect("the fixture holds the index");
    assert_eq!(found, [(at, at + pattern.len())]);
    assert_eq!(
        unread.len(),
        1,
        "the table whose default tree-sitter-sequel misreads is unread"
    );
}

#[test]
fn a_rust_metavariable_stands_for_a_name_in_a_path_and_in_a_field() {
    let text = "fn f(file: &mut T) -> Option<Self> { file.links = true; Some(Self::Min(size)) }";
    for (pattern, matched) in [
        ("Some(Self::$V(size))", "Some(Self::Min(size))"),
        ("file.$F = true", "file.links = true"),
    ] {
        let at = text.find(matched).expect("the fixture holds the match");
        let (found, _) = search(text, pattern, Grammar::Rust);
        assert_eq!(found, [(at, at + matched.len())], "{pattern}");
    }
}

#[test]
fn a_stylesheet_metavariable_stands_for_every_declaration_of_a_rule() {
    let text = ".menu .icon {\n  display: none;\n  color: red;\n}\n.menu { color: red; }\n";
    let end = text.find("\n.menu {").expect("the second rule");
    for pattern in [
        ".menu .icon { $$$A }",
        ".menu .icon { display: none; $$$A }",
    ] {
        let (found, _) = search(text, pattern, Grammar::Css);
        assert_eq!(found, [(0, end)], "{pattern}");
    }
    assert!(compile(".menu { @@ }", None, Grammar::Css).is_err());
}

#[test]
fn a_metavariable_inside_a_name_is_refused_and_one_inside_a_string_is_text() {
    for (pattern, grammar) in [
        ("Test$NAME()", Grammar::Go),
        ("get_$NAME(x)", Grammar::Python),
        ("before_action :$NAME", Grammar::Ruby),
        ("get$NAME()", Grammar::TypeScript),
        (".btn-$NAME { color: red; }", Grammar::Css),
    ] {
        let refused = compile(pattern, None, grammar).err();
        assert!(
            refused.is_some_and(|reason| reason.contains("whole name")),
            "{pattern}"
        );
    }
    for (pattern, grammar) in [
        ("print(\"$NAME\")", Grammar::Python),
        ("$OBJECT.$NAME($$$ARGS)", Grammar::Python),
        ("$fetch($URL)", Grammar::TypeScript),
        ("echo $HOME", Grammar::Bash),
    ] {
        assert!(compile(pattern, None, grammar).is_ok(), "{pattern}");
    }
}

#[test]
fn a_pattern_with_an_unparsed_part_is_refused_and_is_not_an_answer_with_no_match() {
    let refused = compile("Some(Self::@V(size))", None, Grammar::Rust).err();
    assert!(refused.is_some_and(|reason| reason.contains("parse")));
}

/// The lines that `pattern` matches in `text`, each as the text it covers.
fn found<'t>(text: &'t str, pattern: &str, grammar: Grammar) -> Vec<&'t str> {
    search(text, pattern, grammar)
        .0
        .into_iter()
        .map(|(start, end)| {
            text.get(start..end)
                .expect("a match on character boundaries")
        })
        .collect()
}

#[test]
fn a_go_call_pattern_finds_the_calls_that_a_function_body_holds() {
    let text = "package p\n\nfunc f() {\n\tfmt.Println(x)\n\tif !pkg.OK(x) {\n\t\tr.Use(mw.New(x))\n\t}\n\tt = pkg.A(x) + pkg.B(y)\n}\n";
    let cases: [(&str, &[&str]); 6] = [
        ("fmt.Println($A)", &["fmt.Println(x)"]),
        ("!pkg.OK($A)", &["!pkg.OK(x)"]),
        ("$R.Use(mw.New($A))", &["r.Use(mw.New(x))"]),
        ("pkg.A($A) + pkg.B($B)", &["pkg.A(x) + pkg.B(y)"]),
        ("mw.New", &["mw.New"]),
        ("fmt.Printf($A)", &[]),
    ];
    for (pattern, expected) in cases {
        assert_eq!(found(text, pattern, Grammar::Go), expected, "{pattern}");
    }
}

#[test]
fn a_go_pattern_that_stands_outside_a_function_body_is_read_as_it_is() {
    let text = "package p\n\nimport \"fmt\"\n\nfunc (s *Server) Run(a int) error {\n\treturn nil\n}\n";
    assert_eq!(
        found(text, "import \"fmt\"", Grammar::Go),
        ["import \"fmt\""]
    );
    assert_eq!(
        found(
            text,
            "func ($R *Server) $N($$$P) error { $$$B }",
            Grammar::Go
        )
        .len(),
        1
    );
    assert_eq!(found(text, "Server", Grammar::Go).len(), 0);
    assert!(compile("a(); b()", None, Grammar::Go).is_err());
}

#[test]
fn a_ruby_pattern_finds_calls_with_and_without_parentheses() {
    let text = "class A\n  attr_reader :x\n  def go(a)\n    foo.bar(a) { |b| b }\n    return a if a.nil?\n  end\nend\n";
    assert_eq!(
        found(text, "attr_reader $A", Grammar::Ruby),
        ["attr_reader :x"]
    );
    assert_eq!(
        found(text, "foo.bar($A) { |b| b }", Grammar::Ruby),
        ["foo.bar(a) { |b| b }"]
    );
    assert_eq!(
        found(text, "return $V if $C", Grammar::Ruby),
        ["return a if a.nil?"]
    );
}

#[test]
fn a_file_that_does_not_parse_may_hold_a_match_only_when_it_holds_each_word_of_the_pattern() {
    let holds = |text, pattern| super::may_hold_a_match(text, Some(&literal_words(pattern)));
    assert!(holds("Basic.new(**, &", "Basic.new"));
    assert!(!holds("tag.li(**, &", "Basic.new"));
    assert!(holds("total - tax(", "total-tax"));
    assert!(holds("anything(", "$F($A)"));
    assert!(super::may_hold_a_match("anything(", None));
}

/// tree-sitter-typescript does not read `typeof import("x")` as a type argument of a call.
const VITEST: &str = "import { greet } from \"./greet\";\n\
vi.mock(\"./greet\", async (load) => {\n  \
const actual = await load<typeof import(\"./greet\")>();\n  \
return { ...actual };\n});\n\
greet(1);\nfunction later() { greet(2); }\n";

#[test]
fn a_program_is_searched_past_the_one_statement_its_grammar_misreads() {
    let (found, unread) = search(VITEST, "greet($A)", Grammar::TypeScript);
    assert_eq!(found.len(), 2, "both calls outside the unread statement");
    let [(start, end)] = unread[..] else {
        panic!("one unread statement: {unread:?}");
    };
    assert_eq!(
        &VITEST[start..end],
        "const actual = await load<typeof import(\"./greet\")>();"
    );
}

#[test]
fn an_edit_that_breaks_a_program_is_refused_even_when_another_statement_was_unread() {
    let test = file("src/greet.test.ts");
    let cleanly = |after: &str| parses_cleanly(LanguageName::TypeScript, &test, VITEST, after);
    assert!(cleanly(&VITEST.replace("greet(1)", "hello(1)")));
    assert!(!cleanly(&VITEST.replace("greet(1);", "greet(1")));
}

#[test]
fn repairing_separated_statements_keeps_the_original_bytes_of_every_call() {
    let text = format!("greet('λ');\n{VITEST}greet(3);\n{VITEST}greet(4);").replace('\n', "\r\n");
    let (hits, gaps) = search(&text, "greet($A)", Grammar::TypeScript);
    let slices = |spans: Spans| {
        spans
            .into_iter()
            .map(|(start, end)| &text[start..end])
            .collect::<Vec<_>>()
    };
    assert_eq!(
        slices(hits),
        [
            "greet('λ')",
            "greet(1)",
            "greet(2)",
            "greet(3)",
            "greet(1)",
            "greet(2)",
            "greet(4)"
        ]
    );
    assert_eq!(
        slices(gaps),
        [r#"const actual = await load<typeof import("./greet")>();"#; 2]
    );
}
