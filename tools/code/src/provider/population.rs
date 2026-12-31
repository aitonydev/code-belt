//! Which declarations of a file `unused` judges, from the symbols that the provider names.

use code_contract::WorkspacePath;
use lsp_types::{DocumentSymbol, SymbolKind};

use super::text::Lines;
use super::{Failure, Provider};

/// Which declarations of a file `unused` judges, from the symbols that the provider names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Population {
    /// The symbols at the top level of the file that have a name: what an import can reach.
    /// `export =` names no symbol of its own; the declaration that it exports is judged. A
    /// declaration file (`.d.ts`) is not judged: the compiler reads its ambient declarations,
    /// such as the namespace `JSX`, by name.
    TopLevel,
    /// The items of the file and of its inline modules, and the items of an `impl` of a type
    /// itself. A module is used by its declaration; an item of `impl Trait for Type` is what the
    /// trait requires; a function with `#[test]` or named `main` is called by the harness or the
    /// program start. None of those is judged.
    RustItems,
    /// The classes, modules, constants and methods of a Ruby file, each under the classes and
    /// modules that hold it. `initialize` runs through `new`, and a setter or an operator is called
    /// by its syntax, so none of them is judged.
    RubyMembers,
}

/// A declaration that the provider names in a file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Named {
    /// From the outermost holder inwards: `["Square", "new"]`.
    pub name: Vec<String>,
    /// Where its name starts: the line and the UTF-16 unit, both from 0.
    pub place: (u32, u32),
}

impl Provider {
    /// Keep only the named declarations from each window of full document outlines.
    pub(crate) fn declarations_in(
        &mut self,
        files: &[(&WorkspacePath, &String)],
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Vec<Named>>, Failure> {
        let mut declarations = Vec::with_capacity(files.len());
        for batch in files.chunks(super::AHEAD) {
            let symbols = self.symbols_for(batch, stop)?;
            for ((_, text), symbols) in batch.iter().zip(symbols) {
                let mut named = population_of(self.profile.population, &symbols, text);
                named.sort_by_key(|declared| declared.place);
                declarations.push(named);
            }
        }
        Ok(declarations)
    }
}

/// Whether a symbol that the provider names has a name of the language: `export=` has none.
fn is_a_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|character| character == '_' || character == '$' || character.is_alphanumeric())
}

/// Whether a symbol is a property of an object: the JavaScript server lists the keys of an object
/// literal, such as the options passed to a call, at the top level, and the callee reads them.
const fn is_member(symbol: &DocumentSymbol) -> bool {
    matches!(symbol.kind, SymbolKind::PROPERTY | SymbolKind::FIELD)
}

/// Whether the runtime reads the name by its spelling, with no reference in the code: a Python
/// module's `__all__`, `__version__` or `__getattr__`.
fn is_read_by_name(name: &str) -> bool {
    name.len() > 4 && name.starts_with("__") && name.ends_with("__")
}

const fn start_of(symbol: &DocumentSymbol) -> (u32, u32) {
    let start = symbol.selection_range.start;
    (start.line, start.character)
}

/// The declarations that a population judges among the symbols of `text`, unsorted.
fn population_of(population: Population, symbols: &[DocumentSymbol], text: &str) -> Vec<Named> {
    match population {
        Population::TopLevel => symbols
            .iter()
            .filter(|symbol| is_a_name(&symbol.name) && !is_read_by_name(&symbol.name) && !is_member(symbol))
            .map(|symbol| Named { name: vec![symbol.name.clone()], place: start_of(symbol) })
            .collect(),
        Population::RustItems => {
            let mut named = Vec::new();
            rust_items(symbols, &[], &Lines::of(text), &mut named);
            named
        }
        Population::RubyMembers => {
            let mut named = Vec::new();
            ruby_members(symbols, &[], &mut named);
            named
        }
    }
}

/// The members that `unused` judges in Ruby, from the symbols that ruby-lsp names. A singleton
/// method is named by its own name: `def self.find` declares `find`, and so does a `def find`
/// inside `class << self`, which holds members under the class without a name of its own.
fn ruby_members(symbols: &[DocumentSymbol], holders: &[String], named: &mut Vec<Named>) {
    // Each kind that is judged, and whether it holds members.
    const KINDS: [(SymbolKind, bool); 6] = [
        (SymbolKind::CLASS, true),
        (SymbolKind::MODULE, true),
        (SymbolKind::NAMESPACE, true),
        (SymbolKind::METHOD, false),
        (SymbolKind::FUNCTION, false),
        (SymbolKind::CONSTANT, false),
    ];
    let judged = symbols.iter().filter_map(|symbol| {
        let &(_, holds) = KINDS.iter().find(|(kind, _)| *kind == symbol.kind)?;
        Some((symbol, holds))
    });
    for (symbol, holds) in judged {
        let name = symbol.name.strip_prefix("self.").unwrap_or(&symbol.name);
        let spelled = is_a_name(name.trim_end_matches(['?', '!']));
        let path: Vec<String> = holders
            .iter()
            .cloned()
            .chain(spelled.then(|| name.to_owned()))
            .collect();
        if spelled && name != "initialize" {
            named.push(Named { name: path.clone(), place: start_of(symbol) });
        }
        if holds {
            ruby_members(symbol.children.as_deref().unwrap_or_default(), &path, named);
        }
    }
}

/// The items that `unused` judges in Rust, from the symbols that rust-analyzer names.
fn rust_items(symbols: &[DocumentSymbol], holders: &[String], lines: &Lines<'_>, named: &mut Vec<Named>) {
    for symbol in symbols {
        rust_item(symbol, holders, lines, named);
    }
}

/// The items that `unused` judges in one symbol and the symbols it holds.
fn rust_item(symbol: &DocumentSymbol, holders: &[String], lines: &Lines<'_>, named: &mut Vec<Named>) {
    let children = symbol.children.as_deref().unwrap_or_default();
    match symbol.kind {
        // A module is used by its declaration; its items are judged.
        SymbolKind::MODULE => rust_items(children, holders, lines, named),
        // `impl Type` holds members of the type. `impl Trait for Type` holds what the
        // trait requires: none of it is judged.
        SymbolKind::OBJECT if symbol.name.starts_with("impl ") => {
            if let Some(holder) = inherent_holder(&symbol.name) {
                let holders = [holders, &[holder.to_owned()]].concat();
                rust_items(children, &holders, lines, named);
            }
        }
        _ if is_judged(symbol, lines) => {
            named.push(Named { name: [holders, std::slice::from_ref(&symbol.name)].concat(), place: start_of(symbol) });
        }
        _ => {}
    }
}

/// Whether `unused` judges a symbol that holds no items: not an entry function, and not a
/// field or a variant, whose uses are reads and writes.
fn is_judged(symbol: &DocumentSymbol, lines: &Lines<'_>) -> bool {
    match symbol.kind {
        SymbolKind::FUNCTION => !is_entry(symbol, lines),
        SymbolKind::FIELD | SymbolKind::ENUM_MEMBER => false,
        _ => true,
    }
}

/// The type of `impl Type` or `impl<T> Type<T>`. `None`: an `impl Trait for Type`.
fn inherent_holder(name: &str) -> Option<&str> {
    if name.contains(" for ") {
        return None;
    }
    let the_type = name.trim_start_matches("impl").trim();
    let the_type = the_type.strip_prefix('<').map_or(the_type, |after| {
        after.split_once("> ").map_or(after, |(_, rest)| rest)
    });
    the_type.split('<').next().map(str::trim)
}

/// Whether a function is called by a harness or the program start: `main`, or a function with
/// an attribute whose last word is `test`, on the lines above it.
fn is_entry(symbol: &DocumentSymbol, lines: &Lines<'_>) -> bool {
    if symbol.name == "main" {
        return true;
    }
    (symbol.range.start.line..=symbol.selection_range.start.line)
        .filter_map(|number| lines.line(number).map(|(_, line)| line.trim()))
        .any(|line| line.starts_with("#[") && (line.ends_with("test]") || line.contains("test(")))
}

#[cfg(test)]
mod tests;
