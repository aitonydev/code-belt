use std::ffi::OsString;
use std::panic::catch_unwind;
use std::process::ExitCode;

use ait_core::{Contract, Missing};
use clap::Command;

use super::bind::graft;
use super::binding::Binding;
use super::call::{asks_json, settled};
use super::definition::Executable;
use crate::Tool;
use crate::call::Call;
use crate::cancellation::Cancellation;
use crate::conclusion::Conclusion;

impl<'t> Executable<'t> {
    /// The tool that this definition serves, or the refusal of a call when the contract panics
    /// or the definition has a fault.
    pub(super) fn sound(&self, words: &[OsString]) -> Result<Tool, Conclusion> {
        let call = Call { json: asks_json(words), cancellation: Cancellation::default() };
        let program = words
            .first()
            .map(|word| {
                std::path::Path::new(word)
                    .file_name()
                    .unwrap_or(word.as_os_str())
            })
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let contract = catch_unwind(self.contract).map_err(|payload| settled(call.fault(&program, payload.as_ref())))?;
        let tool = self.tool(&contract);
        let faults = self.faults_of(&tool, None);
        if faults.is_empty() {
            return Ok(tool);
        }
        Err(settled(call.unavailable(Missing {
            what: format!(
                "{program} cannot run: its definition has {}: {}",
                crate::conclusion::count_noun(faults.len(), "fault"),
                faults.join("; ")
            ),
            get_it_with: "a build of the tool whose definition has no fault; its test of `faults()` names each".to_owned(),
        })))
    }

    pub(super) fn tool(&self, contract: &Contract) -> Tool {
        let tool = Tool::from_contract(contract, self.build);
        self.lacks.into_iter().fold(tool, Tool::lacking)
    }

    /// The bindings in the order of the operations of the contract.
    fn ordered(&self, tool: &Tool) -> Vec<&Binding<'t>> {
        tool.keys()
            .filter_map(|key| self.bindings.iter().find(|bound| bound.key == key))
            .collect()
    }

    /// The command line that the bindings make, before the host adds `--json` and `describe`.
    pub(super) fn tree(&self, tool: &Tool) -> Command {
        // clap keeps a name as a static text unless its feature `string` is on; the name is made
        // a few times in each process, so it is kept for the life of the process, as the
        // version line is.
        let name: &'static str = Box::leak(tool.name().to_owned().into_boxed_str());
        let root = Command::new(name)
            .subcommand_required(true)
            .arg_required_else_help(true);
        let root = match self.about {
            Some(about) => root.about(about),
            None => root,
        };
        self.ordered(tool)
            .into_iter()
            .fold(root, |root, bound| graft(root, &bound.words(), bound))
    }

    /// The command line of a call: the tree with what the host adds to every tool.
    pub(super) fn command_line(&self, tool: &Tool) -> Command {
        crate::frame::framed(self.tree(tool), Some(tool))
    }

    /// The definition checked as every call checks it: the name of the tool, or the ending of a
    /// call when the contract panics or the definition has a fault, already written.
    pub fn checked(&self, words: &[OsString]) -> Result<String, ExitCode> {
        self.sound(words)
            .map(|tool| tool.name().to_owned())
            .map_err(|refusal| crate::conclusion::written(&refusal))
    }

    /// The version line of the build.
    #[must_use]
    pub(crate) fn version_line(&self) -> String {
        self.build.line()
    }

    /// The contract of the tool, from its factory.
    #[must_use]
    pub fn contract(&self) -> Contract {
        (self.contract)()
    }
}
