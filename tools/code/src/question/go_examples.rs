//! Go documents a declaration by the name of an `Example` function in the tests of its package, such
//! as `ExampleT_M` for the method `M` of `T`, and `go vet` refuses a name that no declaration has.
//! gopls renames none of these names.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use code_contract::{Gap, SymbolKind, SymbolName, WorkspacePath};

use crate::provider::{Language, Replacement};
use crate::syntax::outline::{self, Item};
use crate::{change, workspace};

use super::Ending;
use super::folder_move::{merge, replacement};
use super::module_move::Edits;

/// A test file that may hold an Example of the renamed symbol.
struct TestFile {
    file: WorkspacePath,
    text: String,
    /// It stands in the folder of the declaration, so its Examples document that package.
    own: bool,
}

/// The names of the Examples of a symbol before and after its rename.
struct Renaming {
    old: String,
    new: String,
    new_name: String,
}

/// Renames each `Example` function whose name documents the symbol: those in the tests of the package
/// that declares `target`, and, since `go vet` also finds the name in a package that a test imports,
/// those elsewhere that the rename edits inside. An Example cannot name a symbol that begins with a
/// small letter, so such a rename leaves each of them as a gap.
pub(super) fn follow(
    root: &Path,
    target: &WorkspacePath,
    name: &SymbolName,
    new_name: &str,
    edits: &mut Edits,
) -> Result<Vec<Gap>, Ending> {
    if Language::of(Path::new(target.as_str())) != Some(Language::Go) {
        return Ok(Vec::new());
    }
    let renaming = Renaming::of(name, new_name);
    let mut gaps = Vec::new();
    for test in test_files(root, target, edits)? {
        let (renamed, open) = renaming.in_file(&test, edits.get(&test.file))?;
        if !renamed.is_empty() {
            merge(edits, Edits::from([(test.file, renamed)]));
        }
        gaps.extend(open);
    }
    Ok(gaps)
}

/// The `_test.go` files of the folder that holds `target`, which its package and its external test
/// package share, and the other test files that the rename edits.
fn test_files(root: &Path, target: &WorkspacePath, edits: &Edits) -> Result<Vec<TestFile>, Ending> {
    let folder = Path::new(target.as_str())
        .parent()
        .unwrap_or_else(|| Path::new(""));
    let held = root.join(folder);
    let (own, _) = workspace::texts_of(root, workspace::reported_path(folder).as_ref(), |path| {
        path.parent() == Some(held.as_path()) && path.to_str().is_some_and(|path| path.ends_with("_test.go"))
    })?;
    let beside: BTreeSet<&WorkspacePath> = own.keys().collect();
    let mut elsewhere = BTreeMap::new();
    for file in edits
        .keys()
        .filter(|file| file.as_str().ends_with("_test.go") && !beside.contains(file))
    {
        elsewhere.insert(file.clone(), workspace::target_text(root, file)?);
    }
    let own = own
        .into_iter()
        .map(|(file, text)| TestFile { file, text, own: true });
    let elsewhere = elsewhere
        .into_iter()
        .map(|(file, text)| TestFile { file, text, own: false });
    Ok(own.chain(elsewhere).collect())
}

impl Renaming {
    fn of(name: &SymbolName, new_name: &str) -> Self {
        let mut parts = name.parts().to_vec();
        let old = documented(&parts);
        if let Some(last) = parts.last_mut() {
            new_name.clone_into(last);
        }
        Self { old, new: documented(&parts), new_name: new_name.to_owned() }
    }

    /// The new names of the Examples that one file holds, given the edits of that file, and a gap for
    /// each one that cannot be renamed.
    fn in_file(&self, test: &TestFile, edits: Option<&Vec<Replacement>>) -> Result<(Vec<Replacement>, Vec<Gap>), Ending> {
        let (mut renamed, mut gaps) = (Vec::new(), Vec::new());
        for item in self.examples(test, edits) {
            if self.new_name.starts_with(char::is_lowercase) {
                gaps.push(self.gap(test, &item));
                continue;
            }
            let new_text = format!("{}{}", self.new, &item.name[self.old.len()..]);
            renamed.push(replacement(
                &test.file,
                &test.text,
                item.start..item.start + item.name.len(),
                new_text,
            )?);
        }
        Ok((renamed, gaps))
    }

    /// The functions of a file that document the symbol: in its own package by the name, elsewhere
    /// by the name and an edit of the rename inside the function.
    fn examples(&self, test: &TestFile, edits: Option<&Vec<Replacement>>) -> Vec<Item> {
        let touched: Vec<usize> = edits
            .into_iter()
            .flatten()
            .filter_map(|edit| change::offset(&test.text, edit.span.start()))
            .collect();
        let documents = |item: &Item| {
            item.kind == SymbolKind::Function
                && is_documented_by(&item.name, &self.old)
                && (test.own
                    || touched
                        .iter()
                        .any(|at| (item.node.0..item.node.1).contains(at)))
        };
        outline::outline(&test.text, &test.file)
            .into_iter()
            .flat_map(|outline| outline.items)
            .filter(documents)
            .collect()
    }

    fn gap(&self, test: &TestFile, item: &Item) -> Gap {
        crate::answer::no_verdict(
            test.file.clone(),
            vec![crate::pattern::position_of(&test.text, item.start)],
            format!(
                "{} documents it by its name, and an Example cannot name `{}`",
                item.name, self.new_name
            ),
        )
    }
}

/// The name of the Example of a symbol, before any suffix.
fn documented(parts: &[String]) -> String {
    format!("Example{}", parts.join("_"))
}

/// Whether an Example of this name documents `symbol`: the symbol itself, or one of its methods or
/// fields, or one of those with a suffix.
fn is_documented_by(example: &str, symbol: &str) -> bool {
    example
        .strip_prefix(symbol)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
}

#[cfg(test)]
#[path = "go_examples_tests.rs"]
mod tests;
