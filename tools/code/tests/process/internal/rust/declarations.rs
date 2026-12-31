//! The declarations that `find` and `show` read from Rust source without a server, and that they
//! are the ones rust-analyzer names.

use ait_core::Outcome;
use code_contract::{FindAnswer, Found, Refs, Selector, SymbolKind, SymbolName, WorkspacePath};

use super::rust_fixture;

/// The declarations of a name answer. A name request answers nothing else.
fn names(value: &FindAnswer) -> &[Found] {
    let FindAnswer::Names { found } = value else {
        panic!("a name request answers names")
    };
    found
}
use crate::{Admission, Code, SessionPolicy};

/// The symbol that `show` gives for `name` in `file`. The answer must be whole: an answer that is
/// not a symbol fails the test.
fn shown_symbol(code: &Code, file: WorkspacePath, name: SymbolName) -> code_contract::ShownSymbol {
    use code_contract::{Show, ShowAnswer};
    let shown = code.show(&Show {
        target: Selector::Symbol { file, name, line: None },
        text: None,
        hierarchy: false,
        budget: None,
        after_line: None,
        after_file: None,
        continuation: None,
    });
    let Outcome::Answered { value: ShowAnswer::Symbol { symbol }, .. } = shown else {
        panic!("{shown:?}")
    };
    symbol
}

#[test]
fn rust_find_and_show_name_a_declaration_and_start_no_server() {
    use code_contract::Find;
    let root = rust_fixture();
    let code = Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call }).expect("fixture");
    let name = SymbolName::new(vec!["helper".to_owned()]).expect("name");
    let found = code.find(&Find::Name { name: name.clone(), expect: None }, || false);
    let Outcome::Answered { value, .. } = found else {
        panic!("{found:?}")
    };
    assert_eq!(names(&value).len(), 1);
    assert_eq!(
        names(&value)[0].declaration.span.to_string(),
        "src/lib.rs:12:4"
    );
    let symbol = shown_symbol(
        &code,
        WorkspacePath::parse("src/lib.rs").expect("file"),
        name,
    );
    assert_eq!(symbol.declarations.len(), 1);
    assert_eq!(
        symbol.declarations[0].source,
        "/// Used by `total`.\nfn helper(side: u32) -> u32 {\n    side + 1\n}"
    );
    assert_eq!(code.servers.programs(), []);
}

#[test]
fn rust_find_omits_body_locals_and_qualified_module_names_work_in_show_and_refs() {
    use code_contract::Find;
    let root = rust_fixture();
    let file = root.path().join("src/lib.rs");
    let mut source = std::fs::read_to_string(&file).expect("fixture source");
    source.push_str("\npub mod nested {\n    pub fn exposed() {}\n    pub fn outer() { fn hidden() {} }\n}\n");
    std::fs::write(&file, source).expect("nested declarations");
    let code = Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call }).expect("fixture");
    let hidden = SymbolName::new(vec!["hidden".to_owned()]).expect("name");
    let found = code.find(&Find::Name { name: hidden, expect: None }, || false);
    let Outcome::Answered { value, .. } = found else {
        panic!("{found:?}")
    };
    assert_eq!(
        names(&value).len(),
        0,
        "a declaration in a function body is outside find's population"
    );
    let name = SymbolName::new(vec!["nested".to_owned(), "exposed".to_owned()]).expect("name");
    let file = WorkspacePath::parse("src/lib.rs").expect("path");
    let symbol = shown_symbol(&code, file.clone(), name.clone());

    assert_eq!(symbol.declarations[0].source, "    pub fn exposed() {}");
    let references = code.refs(
        &Refs { expect: None, target: Selector::Symbol { file, name, line: None }, usage: None, depth: None },
        || false,
    );
    let Outcome::Answered { value, .. } = references else {
        panic!("{references:?}")
    };
    assert_eq!(value.shown.len(), 1);
}

/// Each kind of declaration that rust-analyzer lists, and shapes that it leaves out.
const DECLARED: &str = r#"//! A module.
use std::fmt;
pub use std::collections::BTreeMap as Kept;
/// Documented.
#[derive(Clone)]
pub struct Named<T: Clone> { pub left: T, right: Vec<Option<T>> }
pub(crate) struct Tuple(u8, pub u16);
struct Unit;
pub union Bits { whole: u32, part: [u8; 4] }
#[deprecated]
pub enum Choice { One, Two(u8), Three { inner: u8 } }
pub trait Shape<'a> { const SIDES: u32; type Side; fn area(&self) -> f64; fn unit() -> Self where Self: Sized { todo!() } }
impl<T: Clone> Named<T> { pub fn new(left: T) -> Self { fn local() {} Self { left, right: Vec::new() } } fn r#type(self: &Self) {} }
impl<'a> fmt::Display for &'a Tuple { fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result { Ok(()) } }
impl fmt::Debug for (u8, Tuple) { fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result { Ok(()) } }
pub mod nested { pub static mut COUNT: usize = 0; const _: () = (); pub type Pair<A> = (A, A); mod deeper { pub async unsafe fn go<A>(value: A, (x, y): (u8, u8)) where A: Send {} } }
macro_rules! make { ($name:ident) => { fn $name() {} } }
make!(made);
extern "C" { fn imported(value: i32) -> i32; static FOREIGN: u8; }
fn outer() { struct Local { field: u8 } const INNER: u8 = 0; impl Local { fn method(&self) {} } }
"#;

/// A declaration of either outline: its first and last line and column, its kind and its type.
type Listed = ((u32, u32), (u32, u32), SymbolKind, Option<String>, bool);

/// The kinds of a server's outline as Code Belt names them. Any other kind is a variable.
const KINDS: [(lsp_types::SymbolKind, SymbolKind); 10] = [
    (lsp_types::SymbolKind::FUNCTION, SymbolKind::Function),
    (lsp_types::SymbolKind::METHOD, SymbolKind::Method),
    (lsp_types::SymbolKind::STRUCT, SymbolKind::Struct),
    (lsp_types::SymbolKind::INTERFACE, SymbolKind::Trait),
    (lsp_types::SymbolKind::ENUM, SymbolKind::Enum),
    (lsp_types::SymbolKind::ENUM_MEMBER, SymbolKind::EnumMember),
    (lsp_types::SymbolKind::MODULE, SymbolKind::Namespace),
    (lsp_types::SymbolKind::FIELD, SymbolKind::Property),
    (lsp_types::SymbolKind::TYPE_PARAMETER, SymbolKind::TypeAlias),
    (lsp_types::SymbolKind::OBJECT, SymbolKind::Implementation),
];

/// The declarations of a server's outline outside the bodies of functions. The implementation for a
/// type without a name and the `extern` block are left out: Code Belt lists only their members.
fn listed(symbols: &[lsp_types::DocumentSymbol], into: &mut Vec<Listed>) {
    for symbol in symbols {
        let (start, end) = (symbol.range.start, symbol.range.end);
        let known = KINDS.iter().find(|(native, _)| *native == symbol.kind);
        let kind = known.map_or(SymbolKind::Variable, |(_, kind)| *kind);
        if !symbol.name.ends_with("for (u8, Tuple)") && !symbol.name.starts_with("extern ") {
            into.push((
                (start.line, start.character),
                (end.line, end.character),
                kind,
                symbol.detail.clone(),
                symbol.tags.as_ref().is_some_and(|tags| !tags.is_empty()),
            ));
        }
        if !matches!(kind, SymbolKind::Function | SymbolKind::Method) {
            listed(symbol.children.as_deref().unwrap_or_default(), into);
        }
    }
}

/// The line and column of a byte of an ASCII text, both from zero.
fn at(text: &str, byte: usize) -> (u32, u32) {
    let before = &text[..byte];
    let line = before.matches('\n').count();
    let column = byte - before.rfind('\n').map_or(0, |end| end + 1);
    (
        u32::try_from(line).expect("a line"),
        u32::try_from(column).expect("a column"),
    )
}

#[test]
fn the_outline_from_syntax_has_the_declarations_of_rust_analyzer() {
    let root = rust_fixture();
    let file = WorkspacePath::parse("src/lib.rs").expect("path");
    std::fs::write(root.path().join(file.as_str()), DECLARED).expect("source");
    let code = Code::open(&Admission { workspace: root.path().to_path_buf(), sessions: SessionPolicy::Call }).expect("fixture");
    let mut provider = code
        .lease(
            crate::provider::Language::Rust,
            std::time::Duration::from_secs(60),
            &|| false,
        )
        .unwrap_or_else(|_| panic!("a Rust server"));
    let symbols = provider
        .symbols_in(&file, DECLARED, &|| false)
        .unwrap_or_else(|_| panic!("the outline of the server"));
    let mut expected = Vec::new();
    listed(&symbols, &mut expected);
    let outline = crate::syntax::outline::outline(DECLARED, &file).expect("the source parses");
    let found: Vec<Listed> = outline
        .walk()
        .into_iter()
        .map(|(_, item)| {
            let (start, end) = (at(DECLARED, item.node.0), at(DECLARED, item.node.1));
            (
                start,
                end,
                item.kind,
                item.detail.clone(),
                !item.tags.is_empty(),
            )
        })
        .collect();
    assert_eq!(found, expected);
}
