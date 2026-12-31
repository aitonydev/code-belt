//! Why a change was refused before any of its edits was written: the reasons of a rename, a
//! replacement, a plan and a receipt. A refused change writes no file and leaves no receipt.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{Span, WorkspacePath};

/// Why a change was refused before any of its edits was written. A refused change writes no file
/// and leaves no receipt.
#[derive(Clone, Debug, Deserialize, Eq, thiserror::Error, Hash, Type, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ChangeRefusal {
    /// The new name of a rename is no identifier of the language.
    #[error("{name:?} is no identifier")]
    NotAName { name: String },
    /// A file that the rename edits already spells the new name in code, so the rename could
    /// join two symbols.
    #[error("{name} is already spelled in code where the rename edits: {}", places(.at))]
    NameTaken {
        name: String,
        /// Each place that spells it.
        at: Vec<Span>,
    },
    /// The check of the language could not run before any edit was written, so the change was
    /// not started.
    #[error("`{check}` could not run, so nothing was written: {output}")]
    CheckNotRun {
        /// The check, as a command line.
        check: String,
        /// The end of what the check printed, redacted.
        output: String,
    },
    /// A file of the plan is not a regular file that a change can write: it is a link, a file
    /// with other hard links, not UTF-8 or not readable without following a link.
    #[error("{file} is not a file a change can write: {reason}")]
    UnsafeTarget {
        file: WorkspacePath,
        /// Why the file is refused.
        reason: String,
    },
    /// The platform cannot give the guarantee that a write needs: a write that does not follow
    /// links and replaces a file in one step.
    #[error("this platform cannot write safely: {reason}")]
    UnsupportedWriter {
        /// What the platform cannot do.
        reason: String,
    },
    /// The plan does not hold together: an edit names a file that the plan does not list, a
    /// digest is not a digest, or two edits overlap. Nothing was written.
    #[error("the plan is malformed: {reason}")]
    MalformedPlan {
        /// What is wrong with the plan.
        reason: String,
    },
    /// The receipt of prior file states could not be written, so no path was changed.
    #[error("the receipt of prior file states was not written: {reason}")]
    ReceiptNotWritten {
        /// What stopped the receipt.
        reason: String,
    },
    /// No receipt of this machine has the identifier, or its manifest does not hold together. Nothing
    /// was written.
    #[error("no receipt has the identifier {receipt}, or its manifest does not hold together")]
    ReceiptUnknown {
        /// The identifier that was asked for.
        receipt: String,
    },
    /// The receipt belongs to another checkout.
    #[error("receipt {receipt} belongs to another checkout; run recovery from the original checkout")]
    ReceiptWrongWorkspace {
        /// The identifier that was asked for.
        receipt: String,
    },
    /// The receipt predates checkout binding and cannot authorize a recovery.
    #[error("receipt {receipt} has no recorded checkout: {reason}")]
    ReceiptWithoutWorkspace {
        /// The identifier that was asked for.
        receipt: String,
        /// How to recover the kept bytes.
        reason: String,
    },
    /// The template of a rewrite names a capture that the pattern does not capture, so no match can
    /// be written for it. `capture` is the name without its `$`.
    #[error("the template names ${capture}, which the pattern does not capture")]
    RewriteUnknownCapture { capture: String },
    /// The pattern of a rewrite or a search is not admitted: it is empty, or it does not parse as one
    /// node of its language.
    #[error("the pattern is not admitted: {reason}")]
    PatternNotAdmitted { reason: String },
    /// Two matches of the pattern overlap, so one rewrite cannot write both. Nothing was written.
    #[error("two matches overlap, so one rewrite cannot write both: {first} and {second}")]
    RewriteOverlap { first: Span, second: Span },
    /// The rules of a settled rewrite still changed the text after the last pass that is allowed, so
    /// they do not reach a fixpoint. `pattern` is the text of the rule that changed it last.
    #[error("the rules did not settle: the pattern {pattern} still changed the text on the last pass")]
    RewriteNotSettled { pattern: String },
    /// The rewrite would leave the file without a valid syntax tree. Nothing was written.
    #[error("the rewrite leaves {file} without a valid syntax tree, so nothing was written")]
    RewrittenNotParsed { file: WorkspacePath },
    /// The new text of a replacement is empty, or holds only white space.
    #[error("the new text is empty, so nothing was written")]
    ReplacementEmpty {},
    /// The new text does not parse in the language of its file, or the file does not parse with
    /// it in place.
    #[error("the new text does not parse: {reason}")]
    ReplacementNotParsed {
        /// What does not parse.
        reason: String,
    },
    /// The new text does not declare exactly one item. `declared` names each item that it does
    /// declare, so a text with none has an empty list.
    #[error("the new text must declare exactly one item, and it declares {}", .declared.len())]
    ReplacementDeclarations {
        /// The names of the items of the new text, in order.
        declared: Vec<String>,
    },
    /// The block form of a batch on standard input does not read as a list of edits, so nothing
    /// was written.
    #[error("the batch could not be read: {reason}")]
    BatchNotRead {
        /// What is wrong with the input, with its line.
        reason: String,
    },
    /// Edits of a batch cannot be made. Every one of them is named, and nothing was written.
    #[error("nothing was written, because {} of the edits cannot be made (`--partial` writes the others):{}", .edits.len(), faults(.edits))]
    BatchRefused {
        /// Each edit that cannot be made, in the order of the batch.
        edits: Vec<super::batch::BadEdit>,
    },
    /// The new text of a replacement could not be read from standard input: it is not UTF-8 text,
    /// it is too large, or the read failed.
    #[error("the new text could not be read: {reason}")]
    ReplacementNotRead {
        /// What stopped the read.
        reason: String,
    },
    /// The symbol has more than one declaration in its file, such as the overloads of a function or
    /// the halves of a merged interface. A replacement takes one declaration, so none is replaced.
    #[error("the symbol has {} declarations, and a replacement takes one: {}", .declarations.len(), places(.declarations))]
    TargetSpansSeveral {
        /// Each declaration of the symbol, in order.
        declarations: Vec<Span>,
    },
    /// The declaration has no syntax node of its own, because it is local to the body of a function.
    /// A replacement takes a declaration that `show` outlines.
    #[error("{name} is local to a body, so it has no declaration of its own to replace")]
    TargetNotOutlined {
        /// The name that was asked for.
        name: String,
    },
    /// The language server answered the rename by declining it, as gopls does when the new name
    /// would stop a type satisfying an interface. Nothing was written.
    #[error("the language server declines the rename: {reason}")]
    RenameDeclined {
        /// The reason, as the server said it.
        reason: String,
    },
    /// The span of an action names a place that is not in the text of its file, such as a column
    /// past the end of its line.
    #[error(
        "{}:{}-{} is not in the text of the file; columns are inclusive",
        .span.file(), .span.start(), .span.end()
    )]
    SpanOutsideText { span: Span },
    /// The language server offers no action of this name at the span.
    #[error("no action named {name} is offered at this place; `change list` names what is")]
    ActionNotOffered { name: String },
    /// One statement declares the name together with others, as `const [a, b]` or `int a, b;`
    /// does, so a change of that declaration would take them too. Nothing was written.
    #[error("{name} is declared by one statement with {}{}, and a change of it would take them too; change the statement by hand", .others.join(", "), still_used(.used))]
    SharedDeclaration {
        /// The name that was asked for.
        name: String,
        /// The other names of the statement.
        others: Vec<String>,
        /// Those of `others` that a delete found something to depend on. A replacement does not ask.
        used: Vec<String>,
    },
    /// The action would write code that does not do what the selected code does, and the check of
    /// its language would pass it.
    #[error("{name} is not made here: {reason}")]
    ActionNotSafe { name: String, reason: String },
    /// The live can-delete answer was not a complete yes.
    #[error("the target cannot be deleted: {reason}")]
    DeleteNotAllowed { reason: String },
}

fn still_used(used: &[String]) -> String {
    if used.is_empty() {
        String::new()
    } else {
        format!(" (still used: {})", used.join(", "))
    }
}

/// The edits of a refused batch, each on a line of its own.
fn faults(edits: &[super::batch::BadEdit]) -> String {
    let edits: Vec<String> = edits.iter().map(ToString::to_string).collect();
    format!("\n  {}", edits.join("\n  "))
}

/// The spans of a refusal, each written as it is printed, joined by commas.
fn places(spans: &[Span]) -> String {
    let places: Vec<String> = spans.iter().map(ToString::to_string).collect();
    places.join(", ")
}
