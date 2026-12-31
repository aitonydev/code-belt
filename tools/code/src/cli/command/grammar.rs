//! The grammar of the command line: the clap types that read the arguments of each command. The
//! words of a value are read by `parse`, which keeps the check of each word in one place.

use std::num::NonZeroU32;
use std::path::PathBuf;

use crate::SessionPolicy;
use ait_core::Operation as _;
use clap::{Args, Parser, Subcommand};
use code_contract::{
    Ask, CanDeleteMany, Find, Match, Probe, ProbeName, Reach, Refs, Selector, SessionStatus, SessionStop, Setup, Show,
    SymbolName, Unused, Usage, Uses, WorkspacePath,
};

use super::find_args::FindArgs;
use super::matching_words::MatchingList;
use super::parse::{ScopeTarget, file_or_symbol, reference_target, scope_target};
use super::reach::Reaching;
use super::runtime::RuntimeCommand;
use code_contract::ProbeRuntime;

mod change;
pub(crate) use change::{Batch, Change, Delete, FromInput, Replace, Rewriting};

/// Answers questions about code from compilers and language servers, not text search.
///
/// Use find for declarations, refs for references and can-delete for deletion evidence.
/// Preview a rename with change rename. Read the verdict and gaps before acting.
/// An incomplete result cannot establish absence.
#[derive(Parser)]
#[command(name = "code-belt", version, verbatim_doc_comment)]
pub(crate) struct Arguments {
    #[command(subcommand)]
    pub(crate) operation: Operation,
}

#[derive(Subcommand)]
pub(crate) enum Operation {
    #[command(about = Refs::QUESTION)]
    Refs(Referring),
    /// Say yes or no for each symbol, file or document anchor: can it be deleted?
    CanDelete(Deleting),
    #[command(about = CanDeleteMany::QUESTION, hide = true)]
    CanDeleteMany(Targets),
    #[command(flatten)]
    Declared(Declared),
    #[command(about = Unused::QUESTION)]
    Unused(UnusedArgs),
    /// Plan or apply a change of the code.
    #[command(subcommand)]
    Change(Change),
    #[command(about = Uses::QUESTION)]
    Uses(Referring),
    #[command(about = Match::QUESTION)]
    Match(MatchingList),
    #[command(flatten)]
    Probe(ProbeOperation),
    #[command(about = Reach::QUESTION)]
    Reach(Reaching),
    #[command(flatten)]
    Own(Own),
}

/// The commands about Code Belt itself: many questions in one call, the servers that it keeps, and how
/// a project sets it up.
#[derive(Subcommand)]
pub(crate) enum Own {
    #[command(about = Ask::QUESTION, before_long_help = ASK_HELP)]
    Ask,
    /// The state of the keeper and a workspace's kept session.
    #[command(subcommand)]
    Session(Session),
    #[command(about = Setup::QUESTION)]
    Setup(SettingUp),
}

const ASK_HELP: &str = "Ask several read questions in one call. Standard input holds one command on each line, without the word `code-belt`, with the quotes of a shell:

  refs src/lib.rs#Mailer.send
  find Mailer
  match --language rust --pattern '$A.unwrap()'

Each is answered in order under its own heading with its own verdict, and none stops the next. The exit code is the most serious of them. A command that changes something or reads standard input is refused.";

#[derive(Args)]
pub(crate) struct SettingUp {
    /// Write the guidance to `AGENTS.md`. Without it nothing is written.
    #[arg(long)]
    pub(crate) apply: bool,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

/// The controls of the kept sessions: `session status` and `session stop`.
#[derive(Subcommand)]
pub(crate) enum Session {
    #[command(about = SessionStatus::QUESTION)]
    Status,
    #[command(about = SessionStop::QUESTION)]
    Stop(Folder),
}

/// The questions answered from the declarations of the workspace: `find` and `show`. They are
/// commands of their own on the command line.
#[derive(Subcommand)]
pub(crate) enum Declared {
    #[command(about = Find::QUESTION)]
    Find(FindArgs),
    #[command(about = Show::QUESTION)]
    Show(Shown),
}

#[derive(Args)]
pub(crate) struct UnusedArgs {
    #[command(flatten)]
    pub(crate) expectation: Expectation,
    /// A source file, or a folder of the workspace.
    #[arg(value_name = "PATH", value_parser = scope_target, default_value = ".")]
    pub(crate) scope: ScopeTarget,
    #[command(flatten)]
    pub(crate) workspace: Workspace,
}

/// The static and runtime probes are distinct operations in the command grammar.
#[derive(Subcommand)]
pub(crate) enum ProbeOperation {
    #[command(name = "probe", about = Probe::QUESTION)]
    Scope(ProbeCommand),
    #[command(name = "probe-runtime", about = ProbeRuntime::QUESTION)]
    Runtime(RuntimeCommand),
}

/// One probe over a scope: `code-belt probe <name> --scope <path>`.
#[derive(Args)]
pub(crate) struct ProbeCommand {
    #[command(flatten)]
    pub(crate) expectation: Expectation,
    /// The probe to run.
    #[arg(value_name = "PROBE", value_parser = clap::value_parser!(ProbeName))]
    pub(crate) name: ProbeName,
    /// The source file, or the folder of the workspace, that the probe examines.
    #[arg(long, value_name = "PATH", value_parser = scope_target, default_value = ".")]
    pub(crate) scope: ScopeTarget,
    #[command(flatten)]
    pub(crate) workspace: Workspace,
}

#[derive(Args)]
pub(crate) struct Shown {
    /// A file, or a symbol in the file that declares it: path, path#Name or path#Class.member. Left
    /// out with `--stdin`.
    #[arg(
        value_name = "PATH[#NAME]",
        value_parser = file_or_symbol,
        required_unless_present = "stdin",
        conflicts_with = "stdin"
    )]
    pub(crate) target: Option<(WorkspacePath, Option<SymbolName>)>,
    /// Reads the source of a snippet from standard input, in the language that `--language` names.
    #[arg(long, requires = "language")]
    pub(crate) stdin: bool,
    /// The language of the snippet on standard input, such as `rust` or `typescript`.
    #[arg(long, value_name = "NAME", requires = "stdin")]
    pub(crate) language: Option<String>,
    /// The line of a declaration of the symbol that is meant, when the name selects several.
    #[arg(long, value_name = "N", conflicts_with = "stdin")]
    pub(crate) line: Option<NonZeroU32>,
    /// The supertypes and the subtypes of the named type, instead of its declarations.
    #[arg(long, conflicts_with = "stdin")]
    pub(crate) hierarchy: bool,
    /// The character budget for inlined meaning in a file or folder outline.
    #[arg(long, value_name = "CHARACTERS", conflicts_with_all = ["stdin", "hierarchy"])]
    pub(crate) budget: Option<NonZeroU32>,
    #[command(flatten)]
    pub(crate) workspace: Workspace,
}

/// The option of `find`, `show`, `unused` and `change rename` that is not part of their requests, so it stays on the
/// command line beside `--request -`.
#[derive(Args)]
pub(crate) struct Folder {
    /// The workspace root. Left out: the current folder.
    #[arg(long, value_name = "FOLDER")]
    pub(crate) workspace: Option<PathBuf>,
}

#[derive(Args)]
pub(crate) struct Target {
    /// A file, a document anchor, or a symbol in the file that declares it.
    #[arg(value_name = "PATH[#NAME]", value_parser = reference_target)]
    pub(crate) selector: Selector,
    /// The line of a declaration of the symbol that is meant, when the name selects several.
    #[arg(long, value_name = "N")]
    pub(crate) line: Option<NonZeroU32>,
    #[command(flatten)]
    pub(crate) workspace: Workspace,
}

/// The usage of the occurrences that a question reads, and the levels of its call chain. `refs`
/// and `uses` take both: the levels walk the callers of `refs` and the callees of `uses`.
#[derive(Args)]
pub(crate) struct Chain {
    /// Restrict the question to one usage, such as call or construct.
    #[arg(long, value_parser = clap::value_parser!(Usage))]
    pub(crate) usage: Option<Usage>,
    /// The levels of the call chain, with `--usage call`: the callers of callers for `refs`, the
    /// callees of callees for `uses`, up to five. Left out: the one-level answer.
    #[arg(long, value_name = "N")]
    pub(crate) depth: Option<NonZeroU32>,
}

/// The target, usage and call-chain depth requested by `refs` or `uses`.
#[derive(Args)]
pub(crate) struct Referring {
    #[command(flatten)]
    pub(crate) expectation: Expectation,
    #[command(flatten)]
    pub(crate) target: Target,
    #[command(flatten)]
    pub(crate) chain: Chain,
}

#[derive(Args)]
pub(crate) struct Expectation {
    /// Expect no findings from complete live coverage. A nonempty answer exits 1; gaps never meet it.
    #[arg(long, value_name = "none", value_parser = clap::value_parser!(code_contract::ListExpectation))]
    pub(crate) expect: Option<code_contract::ListExpectation>,
}

/// The option of `refs` that is not part of its request, so it stays on the command line beside
/// `--request -`.
#[derive(Args)]
pub(crate) struct Deleting {
    #[command(flatten)]
    pub(crate) targets: Targets,
    /// The line of a declaration of the symbol that is meant, when the name selects several.
    #[arg(long, value_name = "N")]
    pub(crate) line: Option<NonZeroU32>,
}

#[derive(Args)]
pub(crate) struct Targets {
    /// A file, a document anchor, or a symbol in the file that declares it. Name every one of a list
    /// in one call: the answer then has one verdict for each.
    #[arg(value_name = "PATH[#NAME]", value_parser = reference_target, required = true, num_args = 1..)]
    pub(crate) selectors: Vec<Selector>,
    #[command(flatten)]
    pub(crate) workspace: Workspace,
}

#[derive(Args)]
pub(crate) struct Workspace {
    /// The workspace root. Left out: the current folder.
    #[arg(long, value_name = "FOLDER")]
    pub(crate) workspace: Option<PathBuf>,
    /// How long the language server lives: for this question, or kept for every caller. Left out:
    /// kept when a keeper can run here, else for this question.
    #[arg(long, value_enum, env = "CODE_BELT_SESSIONS")]
    pub(crate) sessions: Option<Lifetime>,
}

impl Workspace {
    pub(super) fn session_policy(&self) -> SessionPolicy {
        self.sessions
            .map_or(SessionPolicy::Preferred, SessionPolicy::from)
    }
}

/// The lifetimes that one command can ask for.
#[derive(Clone, Copy, Debug, Eq, PartialEq, clap::ValueEnum)]
pub(crate) enum Lifetime {
    /// A server for this question alone.
    Call,
    /// The server that the keeper of this machine holds for the workspace.
    Kept,
}

impl From<Lifetime> for SessionPolicy {
    fn from(lifetime: Lifetime) -> Self {
        match lifetime {
            Lifetime::Call => Self::Call,
            Lifetime::Kept => Self::Kept,
        }
    }
}

/// The target as the command line writes it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Symbol {
    pub(crate) file: WorkspacePath,
    pub(crate) name: SymbolName,
}

impl Symbol {
    /// The selector of this symbol, at the declaration on `line` when one is given.
    pub(crate) fn at(self, line: Option<NonZeroU32>) -> Selector {
        Selector::Symbol { file: self.file, name: self.name, line }
    }
}
