use std::num::NonZeroU32;

use code_contract::{Refusal, SymbolName, WorkspacePath};

use super::declarations;
use crate::provider::Language;

fn file() -> WorkspacePath {
    WorkspacePath::parse("src/case.ts").expect("a path inside the workspace")
}

pub(super) fn name(text: &str) -> SymbolName {
    SymbolName::new(text.split('.').map(str::to_owned).collect()).expect("a name")
}

/// The lines of the declarations that the name selects in a TypeScript file, or the refusal.
fn selected(text: &str, wanted: &str, line: Option<u32>) -> Result<Vec<u32>, Refusal> {
    selected_in((&file(), Language::TypeScript, text), wanted, line)
}

fn selected_in(
    (file, language, text): (&WorkspacePath, Language, &str),
    wanted: &str,
    line: Option<u32>,
) -> Result<Vec<u32>, Refusal> {
    declarations(
        file,
        language,
        text,
        &name(wanted),
        line.and_then(NonZeroU32::new),
    )
    .map(|found| {
        found
            .iter()
            .map(|occurrence| occurrence.position.line.get())
            .collect()
    })
}

const TEXT: &str = "\
export function parse(text: string): number;
export function parse(text: number): number;
export function parse(text: unknown): number { return 0; }
export function first(): number { const same = 1; return same; }
export function second(): number { const same = 2; return same; }
function one(same: number) {} function two(same: number) {}
";

#[test]
fn find_names_an_unparsed_candidate_as_a_gap() {
    let (found, gaps) = crate::question::found_in(&file(), "export function broken((", &["broken".into()]);
    assert_eq!(found, Vec::<code_contract::Found>::new());
    assert!(matches!(gaps.as_slice(), [code_contract::Gap::UnparsedFile { file: path, .. }] if *path == file()));
}

#[test]
fn a_name_selects_every_declaration_of_one_symbol() {
    assert_eq!(selected(TEXT, "parse", None), Ok(vec![1, 2, 3]));
    // The line of one overload selects the symbol, and the other overloads come with it.
    assert_eq!(selected(TEXT, "parse", Some(2)), Ok(vec![1, 2, 3]));
    assert_eq!(selected(TEXT, "same", Some(5)), Ok(vec![5]));
}

#[test]
fn a_name_that_selects_no_symbol_or_several_is_refused_with_the_reason() {
    let lines = |refusal: Refusal| match refusal {
        Refusal::TargetAmbiguous { declarations } => declarations
            .iter()
            .map(|span| span.start().line.get())
            .collect::<Vec<_>>(),
        other => panic!("another refusal: {other}"),
    };
    assert_eq!(
        selected(TEXT, "same", None).map_err(lines),
        Err(vec![4, 5, 6, 6])
    );
    // Two symbols are declared on line 6, so that line selects neither.
    assert_eq!(
        selected(TEXT, "same", Some(6)).map_err(lines),
        Err(vec![6, 6])
    );
    for (wanted, line) in [("missing", None), ("parse", Some(4)), ("same", Some(1))] {
        assert_eq!(
            selected(TEXT, wanted, line),
            Err(Refusal::SymbolNotFound { file: file(), name: name(wanted) }),
            "{wanted} at {line:?}"
        );
    }
}

#[test]
fn a_java_line_selects_one_overload_and_a_bare_name_is_refused() {
    let file = WorkspacePath::parse("src/Owner.java").expect("a path inside the workspace");
    let text = "class Owner {\n  void pet(String name) {}\n  void pet(Integer id) {}\n}\n";
    let selected = |line: Option<u32>| selected_in((&file, Language::Java, text), "Owner.pet", line);
    assert_eq!(selected(Some(3)), Ok(vec![3]));
    assert!(matches!(selected(None), Err(Refusal::TargetAmbiguous { declarations }) if declarations.len() == 2));
}

#[test]
fn a_bare_python_name_is_the_module_level_declaration_where_the_module_has_one() {
    let file = WorkspacePath::parse("src/case.py").expect("a path inside the workspace");
    let text = "class Holder:\n    def build(self): return 1\n\n\ndef build(): return 2\n\n\nclass Other:\n    def run(self): return 3\n\n\nclass Last:\n    def run(self): return 4\n";
    let selected = |wanted: &str| selected_in((&file, Language::Python, text), wanted, None);
    assert_eq!(selected("build"), Ok(vec![5]));
    assert_eq!(selected("Holder.build"), Ok(vec![2]));
    // Where only methods have the name, it still selects neither.
    assert!(matches!(selected("run"), Err(Refusal::TargetAmbiguous { declarations }) if declarations.len() == 2));
}
