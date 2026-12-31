//! The tool as the host serves it: its operation list, its build, its readings and the hook
//! of what this machine lacks.
use std::io::IsTerminal;

use ait_core::{Missing, OutcomeKind};
use serde::Deserialize;
use serde_json::Value;

use super::model::{DescriptionSection, List, Reading};
use crate::Build;
use crate::conclusion::{Conclusion, named};
use ait_core::OperationEntry;

/// A tool as the host serves it: the operation list of its contract, its build, its second
/// readings and what this machine lacks for each operation.
#[derive(Debug)]
pub struct Tool {
    pub(super) name: String,
    pub(super) declared: Vec<OperationEntry>,
    pub(super) build: Build,
    pub(super) readings: Vec<Reading>,
    pub(super) lacks: fn(&str) -> Vec<Missing>,
    pub(super) description_section: Option<DescriptionSection>,
    pub(super) identity: Option<String>,
    /// The key of the section of `describe` that the contract declares.
    pub(super) declared_section: Option<String>,
    names_its_ending: bool,
}

/// The hook of a tool that lacks nothing on any machine.
const fn nothing(_: &str) -> Vec<Missing> {
    Vec::new()
}

impl Tool {
    /// The tool whose contract generates `operations`, the text of its operation list.
    ///
    /// # Panics
    ///
    /// When `operations` is not an operation list. It is made by the contract crate of the
    /// tool, and the test of the generated files holds its form.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "the operation list is generated from the contract's types, and its own test holds its form"
    )]
    pub fn new(operations: &str, build: Build) -> Self {
        let list: List = serde_json::from_str(operations).expect("the text of an operation list");
        let declared = list
            .operations
            .iter()
            .map(|operation| OperationEntry::deserialize(operation).expect("each operation names its key, command and types"))
            .collect();
        Self {
            name: list.tool,
            declared,
            build,
            readings: Vec::new(),
            lacks: nothing,
            description_section: None,
            identity: None,
            declared_section: list.description.map(|declared| declared.section),
            names_its_ending: false,
        }
    }

    /// Binds negotiation to this contract. A JSON operation list alone grants no authority to
    /// negotiate a request: the executable names the operations it binds.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "an embedded or built contract holds a valid operation list; its freshness test proves it"
    )]
    pub fn from_contract(contract: &ait_core::Contract, build: Build) -> Self {
        let operations = contract.operations();
        let list: List = serde_json::from_str(operations).expect("a contract's operation list");
        let mut tool = Self::new(operations, build);
        tool.identity = list.identity;
        tool
    }

    /// Names an ending that is not a complete answer on standard error too, when standard output
    /// is a pipe or a file. For a tool whose callers filter its answers and so lose its exit code.
    #[must_use]
    pub const fn naming_its_ending(mut self) -> Self {
        self.names_its_ending = true;
        self
    }

    pub(crate) fn concluded(&self, conclusion: Conclusion) -> Conclusion {
        if self.names_its_ending {
            named(conclusion, std::io::stdout().is_terminal())
        } else {
            conclusion
        }
    }

    pub(crate) fn agreement(&self, command: &str, key: &str) -> Option<&str> {
        let operation = self
            .declared
            .iter()
            .find(|operation| operation.command == command)?;
        (operation.key == key)
            .then_some(self.identity.as_deref())
            .flatten()
    }

    /// The key of each operation of the contract, in its order.
    pub(crate) fn keys(&self) -> impl Iterator<Item = &str> {
        self.declared.iter().map(|operation| operation.key.as_str())
    }

    pub(crate) fn identity(&self) -> Option<&str> {
        self.identity.as_deref()
    }

    /// Names `command` as a second reading of the operation whose command is `of`. Its reason
    /// belongs beside the call, where a reader of the tool's `main` sees it. Both forms of
    /// `describe` list the reading alongside the unchanged operation list.
    #[must_use]
    pub fn reading(mut self, command: &'static str, of: &'static str) -> Self {
        self.readings.push(Reading { command, of });
        self
    }

    /// The hook that says, for the key of one operation, what this machine lacks to run it, each
    /// with the command that gets it. Left out: nothing is ever lacking.
    #[must_use]
    pub fn lacking(mut self, lacks: fn(&str) -> Vec<Missing>) -> Self {
        self.lacks = lacks;
        self
    }

    /// Adds tool-owned information to `describe`, under a key in JSON and after the main text.
    /// The host's fields take precedence over the section.
    #[must_use]
    pub const fn describe_section(mut self, key: &'static str, read: fn() -> (Value, String)) -> Self {
        self.description_section = Some(DescriptionSection { key, read });
        self
    }

    /// The name of the tool's executable, as its contract names it.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) const fn build(&self) -> &Build {
        &self.build
    }

    /// When the call of `command` ended with `kind` and its operation does not declare that
    /// ending: the fault, in words. A second reading is judged by its operation.
    pub(crate) fn undeclared(&self, command: &str, kind: OutcomeKind) -> Option<String> {
        let command = self
            .readings
            .iter()
            .find(|reading| reading.command == command)
            .map_or(command, |reading| reading.of);
        let operation = self
            .declared
            .iter()
            .find(|operation| operation.command == command)?;
        (!operation
            .endings
            .iter()
            .any(|ending| ending == kind.as_str()))
        .then(|| {
            format!(
                "fault of {}: {command} ended {}, which its declaration does not list ({})",
                self.name,
                kind.as_str(),
                operation.endings.join(", ")
            )
        })
    }
}
