//! Tests of the outline of a file.

use code_contract::{SymbolKind, WorkspacePath};

use super::{Item, outline};

fn file() -> WorkspacePath {
    WorkspacePath::parse("src/case.ts").expect("a path")
}

fn line(text: &str, byte: usize) -> usize {
    text[..byte].matches('\n').count() + 1
}

/// Each item as (name, kind, exported, first line, last line), with its members.
fn shape(text: &str, items: &[Item]) -> Vec<(String, SymbolKind, bool, usize, usize, Vec<String>)> {
    items
        .iter()
        .map(|item| {
            (
                item.name.clone(),
                item.kind,
                item.exported,
                line(text, item.node.0),
                line(text, item.node.1),
                item.members
                    .iter()
                    .map(|member| member.name.clone())
                    .collect(),
            )
        })
        .collect()
}

// Expected values are read off the text by hand: each declaration's first and last line,
// and whether an `export` or an `export { }` names it.
const TEXT: &str = "\
import { greet, other as renamed } from './named';
import type Shape from './shape';
import * as all from './all';
export class Counter {
  count = 0;
  constructor(private depth: number) {}
  get value(): number { return 1; }
}
function helper(): void {
  const local = 1;
}
export { helper };
export { greet as hello } from './named';
export * from './star';
interface Plain { a: number }
export const one = 1, two = 2;
export namespace Api {
  export const limit = 1;
}
";

#[test]
fn the_outline_holds_each_top_level_declaration_with_its_kind_extent_and_members() {
    let text = TEXT;
    let found = outline(text, &file()).expect("the text parses");
    assert_eq!(
        shape(text, &found.items),
        [
            (
                "Counter".to_owned(),
                SymbolKind::Class,
                true,
                4,
                8,
                vec!["count".to_owned(), "depth".to_owned(), "value".to_owned()]
            ),
            (
                "helper".to_owned(),
                SymbolKind::Function,
                true,
                9,
                11,
                vec![]
            ),
            (
                "Plain".to_owned(),
                SymbolKind::Interface,
                false,
                15,
                15,
                vec!["a".to_owned()]
            ),
            ("one".to_owned(), SymbolKind::Variable, true, 16, 16, vec![]),
            ("two".to_owned(), SymbolKind::Variable, true, 16, 16, vec![]),
            (
                "Api".to_owned(),
                SymbolKind::Namespace,
                true,
                17,
                19,
                vec!["limit".to_owned()]
            ),
        ]
    );
    let heads: Vec<&str> = found.items.iter().map(|item| item.head.as_str()).collect();
    assert_eq!(
        heads,
        [
            "export class Counter",
            "function helper(): void",
            "interface Plain",
            "export const one = 1, two = 2",
            "export const one = 1, two = 2",
            "export namespace Api",
        ]
    );
    // A local of a function body is in no outline.
    assert!(found.walk().iter().all(|(_, item)| item.name != "local"));
}

#[test]
fn the_outline_names_each_import_and_each_re_export() {
    let found = outline(TEXT, &file()).expect("the text parses");
    let imports: Vec<(&str, Option<&str>, &str, bool)> = found
        .imports
        .iter()
        .map(|import| {
            (
                import.local.as_str(),
                import.imported.as_deref(),
                import.from.as_str(),
                import.type_only,
            )
        })
        .collect();
    assert_eq!(
        imports,
        [
            ("greet", None, "./named", false),
            ("renamed", Some("other"), "./named", false),
            ("Shape", Some("default"), "./shape", true),
            ("all", Some("*"), "./all", false),
        ]
    );
    let re_exports: Vec<(&str, &str)> = found
        .re_exports
        .iter()
        .map(|it| (it.name.as_str(), it.from.as_str()))
        .collect();
    assert_eq!(re_exports, [("hello", "./named"), ("*", "./star")]);
}

#[test]
fn a_file_that_cannot_be_parsed_has_no_outline_and_not_an_empty_one() {
    assert!(outline("export function (((", &file()).is_none());
}

// Expected values are read off the text by hand: what each assignment adds, and on which lines.
const COMMONJS: &str = "\
function View(name) {
  this.name = name;
}

View.prototype.lookup = function lookup(name) {
  return name;
};

exports.normalizeType = function (type) {
  return type;
};
module.exports.compileTrust = (value) => value;
exports.version = '1';
Missing.prototype.render = function () {};
other.prototype = {};
module.exports = View;
";

#[test]
fn a_commonjs_module_declares_its_exports_and_prototype_methods_by_assignment() {
    let file = WorkspacePath::parse("lib/view.js").expect("a path");
    let found = outline(COMMONJS, &file).expect("the text parses");
    let lookup = vec!["lookup".to_owned()];
    let expected = [
        ("View".to_owned(), SymbolKind::Function, false, 1, 3, lookup),
        (
            "normalizeType".to_owned(),
            SymbolKind::Function,
            true,
            9,
            11,
            Vec::new(),
        ),
        (
            "compileTrust".to_owned(),
            SymbolKind::Function,
            true,
            12,
            12,
            Vec::new(),
        ),
        (
            "version".to_owned(),
            SymbolKind::Variable,
            true,
            13,
            13,
            Vec::new(),
        ),
    ];
    assert_eq!(shape(COMMONJS, &found.items), expected);
    let method = &found.items[0].members[0];
    let lines = (line(COMMONJS, method.node.0), line(COMMONJS, method.node.1));
    assert_eq!((method.kind, lines), (SymbolKind::Method, (5, 7)));
}
