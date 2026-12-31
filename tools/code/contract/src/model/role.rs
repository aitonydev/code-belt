use super::workspace::WorkspacePath;
use serde::{Deserialize, Serialize};
use specta::Type;

/// What a source file is for, by a rule on its path. It is derived, never stored.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    /// Code that the product ships.
    Product,
    /// A test: a folder `test`, `tests`, `__tests__` or `e2e`, a name with `.test.` or `.spec.`, or a
    /// name its language's runner collects: `*_test.go`, `test_*.py`, `*_test.py`, `conftest.py`,
    /// `*_test.rb` or `*_spec.rb`.
    Test,
    /// Code that a generator wrote: a folder `generated` or `__generated__`, or a name with `.gen.`.
    Generated,
    /// Code that builds or runs the product: a first folder `tools`, `scripts` or `bin`, or a
    /// name with `.config.`.
    Tooling,
}

impl FileRole {
    /// What a source file is for, by a rule on its path (derived, never stored). The rules
    /// are tried in this order: generated, test, tooling; any other file is product.
    pub fn of(file: &WorkspacePath) -> Self {
        let parts: Vec<&str> = file.as_str().split('/').collect();
        let (folders, name) = parts.split_at(parts.len().saturating_sub(1));
        let name = name.first().copied().unwrap_or_default();
        ROLE_RULES
            .iter()
            .find(|rule| rule.holds(folders, name))
            .map_or(Self::Product, |rule| rule.role)
    }
}

/// One rule of [`FileRole::of`]: a file has the role when one of its folders (or only its first
/// folder) is one of `folders`, its name holds one of `marks`, or its name starts and ends as one
/// pair of `affixes` says.
struct RoleRule {
    role: FileRole,
    folders: &'static [&'static str],
    first_folder_only: bool,
    marks: &'static [&'static str],
    affixes: &'static [(&'static str, &'static str)],
}

impl RoleRule {
    fn holds(&self, folders: &[&str], name: &str) -> bool {
        let searched = if self.first_folder_only {
            folders.get(..1).unwrap_or_default()
        } else {
            folders
        };
        searched.iter().any(|folder| self.folders.contains(folder))
            || self.marks.iter().any(|mark| name.contains(mark))
            || self
                .affixes
                .iter()
                .any(|(start, end)| name.starts_with(start) && name.ends_with(end))
    }
}

/// The rules of [`FileRole::of`], in the order in which they are tried.
const ROLE_RULES: [RoleRule; 3] = [
    RoleRule {
        role: FileRole::Generated,
        folders: &["generated", "__generated__"],
        first_folder_only: false,
        marks: &[".gen."],
        affixes: &[],
    },
    RoleRule {
        role: FileRole::Test,
        folders: &["test", "tests", "__tests__", "e2e"],
        first_folder_only: false,
        marks: &[".test.", ".spec."],
        affixes: &[
            ("", "_test.go"),
            ("test_", ".py"),
            ("", "_test.py"),
            ("conftest", ".py"),
            ("", "_test.rb"),
            ("", "_spec.rb"),
        ],
    },
    RoleRule {
        role: FileRole::Tooling,
        folders: &["tools", "scripts", "bin"],
        first_folder_only: true,
        marks: &[".config."],
        affixes: &[],
    },
];
