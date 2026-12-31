use code_contract::{SymbolKind, WorkspacePath};

use super::{Grammar, name_in_file, outline};

fn names(text: &str, grammar: Grammar) -> Vec<String> {
    outline(text, grammar)
        .expect("the text parses")
        .walk()
        .into_iter()
        .map(|(name, _)| name.join("."))
        .collect()
}

#[test]
fn a_go_file_outlines_its_functions_methods_types_and_constants() {
    let text = "package mux\n\nconst Limit = 3\n\ntype Mux struct {\n\tpattern string\n}\n\nfunc NewMux() *Mux {\n\tlocal := 1\n\treturn nil\n}\n\nfunc (m *Mux) Route() {}\n";
    assert_eq!(
        names(text, Grammar::Go),
        ["Limit", "Mux", "Mux.pattern", "Mux.Route", "NewMux"]
    );
}

#[test]
fn a_go_file_outlines_every_name_it_declares_outside_a_function() {
    let text = "package p\n\ntype S interface {\n\tfmt.Stringer\n\tGet() string\n}\n\ntype A = S\n\ntype M struct {\n\t*sync.Mutex\n\tx, y int\n}\n\nconst First, Second = 1, 2\n\nvar Left, Right int\n";
    assert_eq!(
        names(text, Grammar::Go),
        [
            "S", "S.Get", "A", "M", "M.Mutex", "M.x", "M.y", "First", "Second", "Left", "Right"
        ]
    );
}

#[test]
fn a_go_method_is_held_by_its_receiver_type_wherever_the_type_is_declared() {
    let text = "package set\n\nfunc (s Set[K, V]) Len() int { return 0 }\n\ntype Set[K comparable, V any] struct{}\n\nfunc (*Other) Close() {}\n";
    let outlined = outline(text, Grammar::Go).expect("the text parses");
    assert_eq!(
        names(text, Grammar::Go),
        ["Set", "Set.Len", "Other", "Other.Close"]
    );
    assert_eq!(
        outlined
            .declared(&["Set".to_owned(), "Len".to_owned()])
            .len(),
        1
    );
    // `Other` is declared in another file: this file declares its method, not the type.
    assert_eq!(
        outlined
            .declared(&["Other".to_owned(), "Close".to_owned()])
            .len(),
        1
    );
    assert_eq!(outlined.declared(&["Other".to_owned()]).len(), 0);
    // The holder stands at the place where the receiver spells the type's name.
    let holder = outlined
        .items
        .iter()
        .find(|item| item.name == "Other")
        .expect("a holder for Other");
    assert_eq!(&text[holder.start..holder.end], "Other");
}

#[test]
fn a_go_type_is_a_struct_an_interface_or_a_type_by_what_it_declares() {
    let text = "package shape\n\ntype Point struct{ X int }\n\ntype Shape interface{ Area() int }\n\ntype Meters int\n";
    let outlined = outline(text, Grammar::Go).expect("the text parses");
    let kinds: Vec<_> = outlined
        .items
        .iter()
        .map(|item| (item.name.as_str(), item.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("Point", SymbolKind::Struct),
            ("Shape", SymbolKind::Interface),
            ("Meters", SymbolKind::TypeAlias)
        ]
    );
}

#[test]
fn a_java_class_holds_its_fields_constructors_and_methods() {
    let text = "class Reader {\n  private int limit;\n  Reader() {}\n  void setNestingLimit(int limit) { int local = 0; }\n  enum Mode { STRICT }\n}\n";
    assert_eq!(
        names(text, Grammar::Java),
        [
            "Reader",
            "Reader.limit",
            "Reader.Reader",
            "Reader.setNestingLimit",
            "Reader.Mode",
            "Reader.Mode.STRICT"
        ]
    );
}

#[test]
fn a_ruby_module_holds_its_methods_and_constants() {
    let text = "module Rack\n  module Utils\n    LIMIT = 2\n    def clean_path_info(path)\n      parts = []\n    end\n    def self.best_q_match(header)\n    end\n  end\nend\n";
    assert_eq!(
        names(text, Grammar::Ruby),
        [
            "Rack",
            "Rack.Utils",
            "Rack.Utils.LIMIT",
            "Rack.Utils.clean_path_info",
            "Rack.Utils.best_q_match"
        ]
    );
}

#[test]
fn a_file_that_does_not_parse_has_no_outline() {
    assert!(outline("func (", Grammar::Go).is_none());
}

#[test]
fn a_name_in_a_string_or_comment_is_not_code_and_its_declaration_is_named() {
    let file = WorkspacePath::parse("mux.go").expect("a path");
    let text = "package mux\n\n// NewMux builds one.\nfunc NewMux() {}\n\nvar label = \"NewMux\"\nvar made = NewMux\n";
    let found = name_in_file(text, &file, "NewMux").expect("the file parses");
    let mut code: Vec<usize> = found.code.into_iter().collect();
    code.sort_unstable();
    let declared = text.find("NewMux()").expect("the declaration");
    assert_eq!(code, [declared, text.rfind("NewMux").expect("the use")]);
    assert_eq!(found.declares.into_iter().collect::<Vec<_>>(), [declared]);
}

#[test]
fn a_java_escape_is_read_where_it_cannot_change_a_token_and_refused_where_it_can() {
    for read in [
        r#"class Text { String s = "caf\u00e9"; String t = "\\u2028"; }"#,
        r"class Text { char c = '\u0041'; /* \u0042 */ }",
    ] {
        assert!(Grammar::Java.tree(read).is_some(), "{read}");
    }
    for refused in [
        r"class Entry { int n\u0065edle; }",
        r#"class Entry { String s = "\u0022"; }"#,
        "class Entry { // \\u000a int hidden; \n}",
    ] {
        assert!(Grammar::Java.tree(refused).is_none(), "{refused}");
    }
}

#[test]
fn a_java_type_is_named_alone_and_its_constructor_by_its_holder() {
    let text = "class Reader {\n  Reader() {}\n}\n";
    let outlined = outline(text, Grammar::Java).expect("the text parses");
    let named = |name: &[&str]| {
        outlined
            .declared(
                &name
                    .iter()
                    .map(|part| (*part).to_owned())
                    .collect::<Vec<_>>(),
            )
            .len()
    };
    assert_eq!(named(&["Reader"]), 1, "the type, not its constructor");
    assert_eq!(
        named(&["Reader", "Reader"]),
        1,
        "the constructor, named by its holder"
    );
}

#[test]
fn a_ruby_call_that_forwards_its_anonymous_block_without_parentheses_is_read() {
    let text = "module Helper\n  def wrap(room, &)\n    tag.div id: room, data: {\n      a: 1\n    }, &\n  end\n\n  def title(author)\n    tag.span author, & # forwarded\n  end\nend\n";
    assert_eq!(
        names(text, Grammar::Ruby),
        ["Helper", "Helper.wrap", "Helper.title"]
    );
    let file = WorkspacePath::parse("helper.rb").expect("a path");
    let found = name_in_file(text, &file, "author").expect("the file parses");
    let mut code: Vec<usize> = found.code.into_iter().collect();
    code.sort_unstable();
    assert_eq!(
        code,
        [
            text.find("(author)").expect("the parameter") + 1,
            text.find("author, &").expect("the argument")
        ]
    );
}

#[test]
fn a_ruby_file_broken_elsewhere_is_still_not_read_when_it_forwards_a_block() {
    assert!(outline("def wrap(&)\n  tag.div 1, &\nend\ndef (\n", Grammar::Ruby).is_none());
}

fn imported(text: &str, grammar: Grammar) -> Vec<&str> {
    super::import_places(text, grammar)
        .expect("the text parses")
        .into_iter()
        .map(|place| &text[place])
        .collect()
}

#[test]
fn each_go_import_is_read_at_its_path_between_the_quotes() {
    let text = "package a\n\nimport \"fmt\"\n\nimport (\n\tlog \"example.com/m/log\"\n\t_ `example.com/m/raw`\n)\n";
    assert_eq!(
        imported(text, Grammar::Go),
        ["fmt", "example.com/m/log", "example.com/m/raw"]
    );
}

#[test]
fn each_java_import_is_read_at_the_last_name_it_imports() {
    let text = "package a;\n\nimport java.util.List;\nimport static org.m.Util.max;\nimport org.m.model.*;\n\nclass A {}\n";
    assert_eq!(imported(text, Grammar::Java), ["List", "max", "model"]);
}

#[test]
fn a_file_that_does_not_parse_names_no_import() {
    assert!(super::import_places("package a\n\nimport (\n", Grammar::Go).is_none());
    let newer = "package a\n\nimport \"b/c\"\n\nfunc f() { g(&T{A: new(\"x\")}) }\n";
    assert_eq!(
        super::import_places(newer, Grammar::Go).map(|places| places.len()),
        Some(1),
        "a fault after the imports hides none"
    );
}

#[test]
fn a_go_effect_that_no_name_shows_is_found_and_an_interface_assertion_is_not() {
    let text =
        "package p\n\nimport (\n\t_ \"embed\"\n\t_ \"image/png\"\n)\n\nvar _ Store = (*Mem)(nil)\n\nvar _ = register(\"x\")\n";
    let found = super::unnamed_effects(text).expect("the text parses");
    let spelled: Vec<&str> = found.iter().map(|at| &text[*at..*at + 8]).collect();
    assert_eq!(spelled, ["\"image/p", "register"]);
}

#[test]
fn a_go_file_that_gives_new_a_value_still_outlines_its_declarations() {
    // Go 1.26 lets `new` take a value, which the grammar reads only as a type.
    let text = "package p\n\nvar v = &Version{Major: new(int32(0)), Name: new(\"a(\")}\n\nfunc After() {\n\t_, _ = new([]byte), renew(1)\n}\n";
    let outlined = outline(text, Grammar::Go).expect("the text parses");
    assert_eq!(names(text, Grammar::Go), ["v", "After"]);
    assert_eq!(outlined.walk().len(), 2);
}

#[test]
fn a_go_alias_is_told_from_a_defined_type() {
    let text = "package p\n\ntype A = http.Handler\n\ntype B http.HandlerFunc\n\ntype (\n\tC[T any] = []T\n\tD int\n)\n";
    let at = |name: &str| text.find(name).expect("the name");
    assert_eq!(
        super::go_alias_names(text),
        [at("A ="), at("C[T")].into_iter().collect()
    );
}

#[test]
fn a_go_embedded_field_uses_its_type_and_a_named_field_declares_its_name() {
    let file = WorkspacePath::parse("a.go").expect("a path");
    let text = "package p\n\ntype eof struct {\n\t*proto.Codec\n\tmarshal bool\n}\n";
    let declares = |name| {
        name_in_file(text, &file, name)
            .expect("the text parses")
            .declares
    };
    assert!(declares("Codec").is_empty());
    assert_eq!(declares("marshal").len(), 1);
}
