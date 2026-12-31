//! The change subcommands of the command line: `rename`, `replace`, `rewrite`, `apply` and `recover`.
//! Each reads its arguments into a value that `commands` turns into a request.

use std::num::NonZeroU32;

use ait_core::Operation as _;
use clap::{Args, Subcommand};
use code_contract::{
    ChangeAction, ChangeActionList, ChangeApply, ChangeBatch, ChangeDelete, ChangeImports, ChangeMove, ChangeRecover,
    ChangeRename, ChangeReplace, ChangeRewrite, ChangeRewriteFile, PatternError, Selector, Span, WorkspacePath,
};

use super::super::matching_words::Matching;
use super::super::parse::{reference_target, scope, span, symbol};
use super::{Folder, Symbol, Workspace};

#[derive(Subcommand)]
pub(crate) enum Change {
    #[command(about = ChangeRename::QUESTION)]
    Rename(Rename),
    #[command(about = ChangeMove::QUESTION)]
    Move(MoveFile),
    #[command(about = ChangeApply::QUESTION)]
    Apply(ApplyPlan),
    #[command(about = ChangeRecover::QUESTION)]
    Recover(Recover),
    #[command(flatten)]
    Input(FromInput),
    #[command(about = ChangeRewrite::QUESTION)]
    Rewrite(Rewriting),
    #[command(about = ChangeRewriteFile::QUESTION)]
    RewriteFile(RuleFile),
    #[command(about = ChangeActionList::QUESTION)]
    List(ActionSpan),
    #[command(about = ChangeAction::QUESTION)]
    Action(ChooseAction),
    #[command(about = ChangeImports::QUESTION)]
    Imports(OrganizeImports),
    #[command(about = ChangeDelete::QUESTION)]
    Delete(Delete),
}

/// The changes whose edits are read from standard input.
#[derive(Subcommand)]
pub(crate) enum FromInput {
    #[command(about = ChangeReplace::QUESTION)]
    Replace(Replace),
    #[command(about = ChangeBatch::QUESTION, before_long_help = BATCH_HELP)]
    Batch(Batch),
}

const BATCH_HELP: &str = "Make many edits in one call. One that cannot be planned stops them all, unless --partial. If a write fails, earlier files stay changed: keep the receipt. Standard input holds one block for each edit, then `end N`, the number of blocks:

  <<<<<<< swap PATH [count=N]        the exact old text, once or N times
  old text
  =======
  new text
  >>>>>>>
  <<<<<<< replace PATH#NAME [line=N]  a whole declaration
  <<<<<<< before PATH#NAME [line=N]   lines before a declaration
  <<<<<<< after PATH#NAME [line=N]    lines after a declaration
  <<<<<<< create PATH                 a new file
  <<<<<<< delete PATH                 a file that nothing depends on
  end N

Every block ends with `>>>>>>>`. An empty new text in a swap removes whole lines. An edit that cannot be made refuses the whole batch; `--partial` makes the others and reports it. When a body holds a line that is exactly the closing or separating fence, write every fence of the input longer. Without --apply nothing is written; the answer is the plan.";

/// `change batch` takes its edits from standard input, in the block form.
#[derive(Args)]
pub(crate) struct Batch {
    /// Write the edits and verify them with the check of each language. Without it, only the plan.
    #[arg(long)]
    pub(crate) apply: bool,
    /// Make the edits that fit and report each other one, in place of refusing the whole batch.
    #[arg(long)]
    pub(crate) partial: bool,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

#[derive(Args)]
pub(crate) struct ActionSpan {
    /// The source range, with inclusive one-based coordinates.
    #[arg(value_name = "PATH:LINE:COLUMN[-LINE:COLUMN]", value_parser = span)]
    pub(crate) span: Span,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

#[derive(Args)]
pub(crate) struct ChooseAction {
    /// The source range, with inclusive one-based coordinates.
    #[arg(value_name = "PATH:LINE:COLUMN[-LINE:COLUMN]", value_parser = span)]
    pub(crate) span: Span,
    /// The stable name returned by `code-belt change list`.
    #[arg(long, value_name = "NAME")]
    pub(crate) action: String,
    /// Write the edit and verify it. Without it, only the plan.
    #[arg(long)]
    pub(crate) apply: bool,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

#[derive(Args)]
pub(crate) struct OrganizeImports {
    /// The source file whose imports the provider should organize.
    #[arg(value_name = "PATH", value_parser = scope)]
    pub(crate) file: WorkspacePath,
    /// Write the edit and verify it. Without it, only the plan.
    #[arg(long)]
    pub(crate) apply: bool,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

/// The source and destination of a move inside the workspace.
/// Whether a rename, a move or a delete is written, and whether over the gaps that its search left.
#[derive(Args)]
pub(crate) struct Writing {
    /// Write the change and verify it with the language check. Without it, only the plan.
    #[arg(long)]
    pub(crate) apply: bool,
    /// Write it although the search left gaps, once you have read the places they name.
    #[arg(long)]
    pub(crate) accept_gaps: bool,
}

#[derive(Args)]
pub(crate) struct MoveFile {
    /// The file or folder to move.
    #[arg(value_name = "FROM", value_parser = scope)]
    pub(crate) from: WorkspacePath,
    /// Where it goes: a path that nothing holds. A file keeps its extension.
    #[arg(value_name = "TO", value_parser = scope)]
    pub(crate) to: WorkspacePath,
    #[command(flatten)]
    pub(crate) writing: Writing,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

#[derive(Args)]
pub(crate) struct Delete {
    /// The symbol (path#Name) or whole source file to delete.
    #[arg(value_name = "PATH#NAME|FILE", value_parser = reference_target)]
    pub(crate) target: Selector,
    /// The line of a declaration when the name selects several.
    #[arg(long, value_name = "N")]
    pub(crate) line: Option<NonZeroU32>,
    #[command(flatten)]
    pub(crate) writing: Writing,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

/// `change rewrite` takes a pattern and its template as `match` takes its pattern, and `--apply`.
#[derive(Args)]
pub(crate) struct Rewriting {
    #[command(flatten)]
    pub(crate) matching: Matching,
    /// The template that replaces each match: each $NAME of it is the text that the match bound to it.
    #[arg(long, value_name = "TEMPLATE")]
    replacement: String,
    /// Write the edits and verify them with the check of the language. Without it, only the plan.
    #[arg(long)]
    apply: bool,
    /// Run the rule until nothing matches, so a match inside a match is rewritten on a later pass.
    /// Several rules come in a request: `--request -` holds them as `rules`.
    #[arg(long)]
    settle: bool,
}

impl Rewriting {
    /// The request that these words make. Only the pattern is checked here, so that a pattern the
    /// contract refuses is named before any file is read; the template is checked by the change.
    pub(crate) fn request(&self) -> Result<ChangeRewrite, PatternError> {
        let matched = self.matching.request()?;
        Ok(ChangeRewrite {
            pattern: matched.pattern,
            replacement: self.replacement.clone(),
            scope: matched.scope,
            apply: self.apply,
            rules: Vec::new(),
            settle: self.settle,
        })
    }
}

/// `change apply` takes its plan from `--request -`, so the command line carries only the folder.
#[derive(Args)]
pub(crate) struct ApplyPlan {
    #[command(flatten)]
    pub(crate) folder: Folder,
}

#[derive(Args)]
pub(crate) struct RuleFile {
    /// Workspace-relative ast-grep YAML rule file; ordered documents use `---`.
    #[arg(value_name = "PATH", value_parser = scope)]
    pub(crate) file: WorkspacePath,
    /// Restrict the source files the rules may rewrite; omitted means the workspace.
    #[arg(long, value_name = "PATH", value_parser = scope)]
    pub(crate) scope: Option<WorkspacePath>,
    /// Write the planned edits and verify them; omitted means preview only.
    #[arg(long)]
    pub(crate) apply: bool,
    /// Repeat a single rule until no effective match remains.
    #[arg(long)]
    pub(crate) settle: bool,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

/// `change recover` takes the receipt that `change apply` printed, and the folder of the workspace.
#[derive(Args)]
pub(crate) struct Recover {
    /// The identifier of the receipt: 32 lowercase hexadecimal digits.
    #[arg(value_name = "RECEIPT", value_parser = receipt_id)]
    pub(crate) receipt: String,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

/// A receipt that starts with a hyphen is an option that was misplaced, so it is refused here. The
/// identifier itself is checked where the receipts are read.
fn receipt_id(value: &str) -> Result<String, String> {
    if value.starts_with('-') {
        Err(format!(
            "'{value}' starts with a hyphen, so it is not a receipt"
        ))
    } else {
        Ok(value.to_owned())
    }
}

#[derive(Args)]
pub(crate) struct Rename {
    /// A symbol in the file that declares it: path#Name or path#Class.member.
    #[arg(value_name = "PATH#NAME", value_parser = symbol)]
    pub(crate) symbol: Symbol,
    /// The line of a declaration of the symbol that is meant, when the name selects several.
    #[arg(long, value_name = "N")]
    pub(crate) line: Option<NonZeroU32>,
    /// The new name: one identifier.
    #[arg(value_name = "NEW_NAME")]
    pub(crate) new_name: String,
    #[command(flatten)]
    pub(crate) writing: Writing,
    #[command(flatten)]
    pub(crate) folder: Workspace,
}

/// `change replace` takes the symbol to replace and its new text, which standard input gives.
#[derive(Args)]
pub(crate) struct Replace {
    /// A declaration in the file that declares it: path#Name or path#Class.member.
    #[arg(value_name = "PATH#NAME", value_parser = symbol)]
    pub(crate) symbol: Symbol,
    /// The line of a declaration of the symbol that is meant, when the name selects several.
    #[arg(long, value_name = "N")]
    pub(crate) line: Option<NonZeroU32>,
    /// Reads the new declaration from standard input. The only value it takes is `-`.
    #[arg(long, value_name = "-", value_parser = standard_input)]
    with: String,
    /// Write the edit and verify it with the type check. Without it, only the plan.
    #[arg(long)]
    pub(crate) apply: bool,
    #[command(flatten)]
    pub(crate) folder: Folder,
}

/// `--with` reads its text from standard input, so its one value is a hyphen. Any other value is a
/// misplaced text, and it is refused here.
fn standard_input(value: &str) -> Result<String, String> {
    if value == "-" {
        Ok(value.to_owned())
    } else {
        Err(format!(
            "'{value}' is not standard input: give -, and the new declaration on standard input"
        ))
    }
}
