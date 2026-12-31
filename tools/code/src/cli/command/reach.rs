//! The options of `reach`: the change it is asked about, and the depth of the reach. A change is a
//! staged change, a range of two Git revisions, the named workspace files, or one changed symbol.

use std::num::NonZeroU32;

use clap::Args;
use code_contract::{ChangeSet, GitRevision, Reach, ReachDepth, WorkspacePath};

use super::Workspace;
use super::grammar::Symbol;
use super::parse::{scope, symbol};

#[derive(Args)]
pub(crate) struct Reaching {
    #[command(flatten)]
    expectation: super::grammar::Expectation,
    /// The change between two Git revisions, as BASE..HEAD.
    #[arg(
        value_name = "BASE..HEAD",
        value_parser = range,
        required_unless_present_any = ["staged", "files", "symbol"],
        conflicts_with_all = ["staged", "files", "symbol"],
    )]
    range: Option<ChangeSet>,
    /// Read the staged change.
    #[arg(long, conflicts_with_all = ["range", "files", "symbol"])]
    staged: bool,
    /// Treat this workspace file as changed. Repeat for more files.
    #[arg(long = "file", value_name = "PATH", value_parser = scope, conflicts_with_all = ["range", "symbol"])]
    files: Vec<WorkspacePath>,
    /// Treat this symbol as changed, as path#Name, and reach the files that refer to it.
    #[arg(long, value_name = "PATH#NAME", value_parser = symbol, conflicts_with_all = ["range", "staged", "files"])]
    symbol: Option<Symbol>,
    /// The line of the declaration of the symbol that is meant, when the name selects several.
    #[arg(long, value_name = "N", requires = "symbol", conflicts_with_all = ["range", "staged", "files"])]
    line: Option<NonZeroU32>,
    /// Follow direct imports only, or follow import chains transitively.
    #[arg(long, value_parser = depth, default_value = "transitive")]
    depth: ReachDepth,
    #[command(flatten)]
    workspace: Workspace,
}

impl Reaching {
    /// The request that these options name, and the folder that the question runs in.
    pub(crate) fn into_request(self) -> (Reach, Workspace) {
        let change = if self.staged {
            ChangeSet::Staged {}
        } else if let Some(symbol) = self.symbol {
            ChangeSet::Symbol { file: symbol.file, name: symbol.name, line: self.line }
        } else {
            self.range.unwrap_or(ChangeSet::Files { files: self.files })
        };
        let request = Reach { expect: self.expectation.expect, change, depth: self.depth };
        (request, self.workspace)
    }
}

fn range(text: &str) -> Result<ChangeSet, &'static str> {
    let (base, head) = text.split_once("..").ok_or("write a range as BASE..HEAD")?;
    Ok(ChangeSet::Range { base: GitRevision::try_from(base.to_owned())?, head: GitRevision::try_from(head.to_owned())? })
}

fn depth(text: &str) -> Result<ReachDepth, &'static str> {
    match text {
        "direct" => Ok(ReachDepth::Direct),
        "transitive" => Ok(ReachDepth::Transitive),
        _ => Err("choose direct or transitive"),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use clap::Parser;

    use super::{depth, range};
    use code_contract::{ChangeSet, ReachDepth, SymbolName, WorkspacePath};

    /// The options of `reach` alone, parsed as a command line.
    #[derive(Parser)]
    struct Probe {
        #[command(flatten)]
        reaching: super::Reaching,
    }

    #[test]
    fn a_symbol_takes_its_line_and_a_line_needs_a_symbol() {
        let probe =
            Probe::try_parse_from(["probe", "--symbol", "src/a.ts#Mailer", "--line", "7"]).expect("a symbol with its line");
        let (request, _) = probe.reaching.into_request();
        assert_eq!(
            request.change,
            ChangeSet::Symbol {
                file: WorkspacePath::parse("src/a.ts").expect("a path"),
                name: SymbolName::new(vec!["Mailer".to_owned()]).expect("a name"),
                line: NonZeroU32::new(7),
            }
        );
        assert!(Probe::try_parse_from(["probe", "--line", "7"]).is_err());
        assert!(Probe::try_parse_from(["probe", "--line", "7", "--staged"]).is_err());
        assert!(Probe::try_parse_from(["probe", "--symbol", "src/a.ts#Mailer", "--staged"]).is_err());
    }

    #[test]
    fn a_range_names_two_revisions_and_refuses_a_flag_as_one() {
        assert!(matches!(range("main..HEAD"), Ok(ChangeSet::Range { .. })));
        assert!(range("main").is_err());
        assert!(range("--output..HEAD").is_err());
    }

    #[test]
    fn the_depth_is_direct_or_transitive_and_nothing_else() {
        assert_eq!(depth("direct"), Ok(ReachDepth::Direct));
        assert_eq!(depth("transitive"), Ok(ReachDepth::Transitive));
        assert!(depth("deep").is_err());
    }
}
