//! The declarations that a language's own toolchain runs with no reference in the code: Go's
//! `main` of package `main`, every `init`, and the tests, benchmarks, fuzz targets and examples
//! of a test file; a Java `main` and the class that holds it.

use std::path::Path;

use code_contract::{LineText, Runnable, RunnableKind, SymbolKind, WorkspacePath};

use super::super::Language;
use crate::syntax::outline::{Item, kept};
use crate::workspace::Occurrence;

/// The runnables among the selected declarations, read from the file's syntax.
pub(crate) fn runnables(file: &WorkspacePath, text: &str, declarations: &[Occurrence]) -> Vec<Runnable> {
    let kind = match Language::of(Path::new(file.as_str())) {
        Some(Language::Go) => RunnableKind::Go,
        Some(Language::Java) => RunnableKind::Java,
        _ => return Vec::new(),
    };
    let Some(outline) = kept(text, file) else {
        return Vec::new();
    };
    let items = outline
        .items
        .iter()
        .flat_map(|item| std::iter::once(item).chain(&item.members));
    let run = |item: &Item| match kind {
        RunnableKind::Go => go_runs(file, text, item),
        _ => java_runs(item),
    };
    items
        .filter_map(|item| {
            let label = run(item)?;
            let at = declarations.iter().find(|at| at.start_byte == item.start)?;
            let label = LineText::around(label, 0..label.len()).ok()?;
            let origin = crate::syntax::origin_for(file);
            Some(Runnable { declaration: at.span(file).ok()?, label, kind, origin })
        })
        .collect()
}

fn go_runs(file: &WorkspacePath, text: &str, item: &Item) -> Option<&'static str> {
    const TESTS: [&str; 4] = ["Test", "Benchmark", "Fuzz", "Example"];
    if item.kind != SymbolKind::Function {
        return None;
    }
    let main = item.name == "main" && text.lines().any(|line| line.trim() == "package main");
    let tested = file.as_str().ends_with("_test.go") && TESTS.iter().any(|prefix| item.name.starts_with(prefix));
    [
        (main, "go run"),
        (tested, "go test"),
        (item.name == "init", "Go package initialisation"),
    ]
    .into_iter()
    .find_map(|(runs, label)| runs.then_some(label))
}

fn java_runs(item: &Item) -> Option<&'static str> {
    let main = |item: &Item| item.name == "main" && item.kind == SymbolKind::Method;
    (main(item) || item.members.iter().any(main)).then_some("java main")
}

#[cfg(test)]
mod tests;
