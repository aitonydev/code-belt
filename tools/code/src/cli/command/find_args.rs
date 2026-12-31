//! The command line of `find`: a name, or the place of an identifier with `--at`. Clap admits exactly
//! one of the two, and the request that they name is built here.

use clap::{ArgGroup, Args};
use code_contract::{Find, Position, SymbolName, WorkspacePath};

use super::grammar::Workspace;
use super::parse::{name, place};

/// `code-belt find NAME`, or `code-belt find --at FILE:LINE:COLUMN`.
#[derive(Args)]
#[command(group(ArgGroup::new("form").args(["name", "at"]).required(true).multiple(false)))]
pub(crate) struct FindArgs {
    #[command(flatten)]
    pub(crate) expectation: super::grammar::Expectation,
    /// The name: Name, or Holder.Name for a member. Left out with `--at`.
    #[arg(value_name = "NAME", value_parser = name)]
    pub(crate) name: Option<SymbolName>,
    /// The place of an identifier: `FILE:LINE:COLUMN`, with the line and the column counted from 1.
    /// Asks what the identifier there refers to. Left out with a name.
    #[arg(long, value_name = "FILE:LINE:COLUMN", value_parser = place)]
    pub(crate) at: Option<(WorkspacePath, Position)>,
    #[command(flatten)]
    pub(crate) workspace: Workspace,
}

impl FindArgs {
    /// The request that the words name. Clap's group admits exactly one of the two forms before
    /// this runs, so the arm that holds neither or both is a proven invariant, not a usage error.
    pub(crate) fn request(&self) -> Find {
        match (&self.name, &self.at) {
            (Some(name), None) => Find::Name { name: name.clone(), expect: self.expectation.expect },
            (None, Some((file, at))) => Find::Place { file: file.clone(), at: *at, expect: self.expectation.expect },
            _ => unreachable!("clap's group admits exactly one of NAME and --at"),
        }
    }
}
