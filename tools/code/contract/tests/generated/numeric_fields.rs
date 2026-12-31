//! The numeric fields of the contract, each with the reason it is numeric. A new number in a type
//! fails the test that reads this list.

pub(super) const NUMERIC_FIELDS: &[&str] = &[
    // The position in the request of an edit that cannot be made, from 1, not a count.
    // The position in the request of a question without a complete answer, from 1, not a count.
    "AskGap.question",
    // The shared outcome of ask: the questions of the request, each a member that was examined.
    "AskOutcome.population",
    "AskReply.population",
    "BadEdit.edit",
    // How often the request says the old text stands in the file: an expectation, not a count.
    "BatchEdit.count",
    // The lines a batch adds to and removes from one file, as a line diff counts them: the answer
    // holds no list of lines.
    "BatchFile.added",
    "BatchFile.removed",
    // The population of one target's answer in can-delete-many: the members its refs examined.
    "CanDeleteEntry.population",
    // The shared outcome of can-delete-many: the members examined across every target.
    "CanDeleteManyOutcome.population",
    "CanDeleteManyReply.population",
    // The level of a call chain, counted from one at its target: a position in the chain, not a count of a list the answer holds.
    "ChainEnd.depth",
    // The level of a call chain, counted from one at its target: a position in the chain, not a count of a list the answer holds.
    "ChainLevel.depth",
    // The line of a declaration that a call chain names: a position in the file, not a count.
    "ChainNode.line",
    // The shared outcome of `change list`: the one source span whose actions it lists.
    "ChangeActionListOutcome.population",
    "ChangeActionListReply.population",
    // The shared outcome of `change action`: the number of planned files that the change covers,
    // whether it wrote them or not.
    "ChangeActionOutcome.population",
    "ChangeActionReply.population",
    // The shared outcome of `change apply`: the number of planned files that the change covers,
    // whether it wrote them or not. Its lists of written and unwritten files are beside it.
    "ChangeApplyOutcome.population",
    "ChangeApplyReply.population",
    // The shared outcome of `change batch`: the number of files that its plan covers.
    "ChangeBatchOutcome.population",
    "ChangeBatchReply.population",
    // A deletion plan touches one file and is judged as a whole.
    "ChangeDeleteOutcome.population",
    "ChangeDeleteReply.population",
    // The position in the request of an edit that a partial batch left out, not a count.
    "ChangeGap.edit",
    // The shared outcome of `change imports`: the number of planned files that the change covers,
    // whether it wrote them or not.
    "ChangeImportsOutcome.population",
    "ChangeImportsReply.population",
    "ChangeMoveOutcome.population",
    "ChangeMoveReply.population",
    // The shared outcome of `change recover`: the number of files that its receipt names.
    "ChangeRecoverOutcome.population",
    "ChangeRecoverReply.population",
    // The shared outcome of `change rename`: one change, judged as a whole.
    "ChangeRenameOutcome.population",
    "ChangeRenameReply.population",
    // The shared outcome of `change replace`: one declaration, judged as one change.
    "ChangeReplaceOutcome.population",
    "ChangeReplaceReply.population",
    // The shared outcome of `change rewrite`: the number of files that its search covered, whether
    // or not an edit was written. Its lists of edits and gaps are beside it.
    "ChangeRewriteFileOutcome.population",
    "ChangeRewriteFileReply.population",
    "ChangeRewriteOutcome.population",
    "ChangeRewriteReply.population",
    // The line of a changed symbol's declaration that is meant: a position in the file that picks
    // one of several declarations of the name, not a count.
    "ChangeSet.line",
    // The line where the closest text parts from an old text, not a count.
    "DifferingLine.line",
    // The count the request expected, echoed back: the lines beside it are what was found.
    "EditFault.expected",
    // The position in the request of the edit that this one overlaps.
    "EditFault.with",
    // Permission and special bits for a file to create, encoded as an integer mode.
    "FileChange.mode",
    // The shared outcome: the number of members that the operation had to examine. Some
    // of them may be named only by an evidence gap, so no list of the answer gives it.
    "FindOutcome.population",
    "FindReply.population",
    // The level of the call chain step that a gap names: a position in the chain, not a count of a list the answer holds.
    "Gap.depth",
    // The line of the declaration that a call chain step asks: a position in the file, not a count.
    "Gap.line",
    // Coordinates of a declaration or position.
    "Lines.first",
    "Lines.last",
    // The population of a match answer, and of its reply: the files the pattern searched.
    "MatchOutcome.population",
    "MatchReply.population",
    // The lines that still spell the old name of a rename, where they are too many to list.
    "Mentions.lines",
    "Position.column",
    "Position.line",
    // The shared outcome of `probe`: the number of files that it examined.
    "ProbeOutcome.population",
    "ProbeReply.population",
    "ProbeRuntimeOutcome.population",
    "ProbeRuntimeReply.population",
    "ReachOutcome.population",
    "ReachReply.population",
    // The distance along a shortest path.
    "Reached.depth",
    // The depth of the call chain that a request asks for: a limit that the request sets, not a count of a list the answer holds.
    "Refs.depth",
    "RefsOutcome.population",
    "RefsReply.population",
    // The deepest call chain that Code Belt answers: a configured limit, not a count of a list the answer holds.
    "Refusal.bound",
    // The depth of the call chain that a refusal names: the request's limit, not a count of a list the answer holds.
    "Refusal.depth",
    // Execution summary: intermediate replacements are coalesced into final edits, so no final list carries their count.
    "RewriteCount.replacements",
    // Zero-based position of the rule in the submitted rewrite request.
    "RewriteCount.rule",
    // The recorded source line and the population of breakpoint sites imported by the operation.
    "RuntimeLocation.line",
    // The line of a declaration or the endpoints of a selected line span.
    "Selector.first",
    "Selector.last",
    "Selector.line",
    // The most servers that the keeper of this machine holds at once: a configured limit, not a
    // count of the answer.
    "SessionStatusAnswer.cap",
    // The most questions that the keeper answers at once: a configured limit, not a count.
    "SessionStatusAnswer.inflightLimit",
    // The shared outcome of `session status`: the servers it examined, which are the entries of
    // `servers`. The toolkit's coverage record holds the number.
    "SessionStatusOutcome.population",
    "SessionStatusReply.population",
    // The shared outcome of `session stop`: the servers it asked to end, which are the entries of
    // `sessions`. The toolkit's coverage record holds the number.
    "SessionStopOutcome.population",
    "SessionStopReply.population",
    "SetupOutcome.population",
    "SetupReply.population",
    // The line where a continued file answer resumes: a position in the file, not a count.
    "Show.afterLine",
    // The characters that a file or folder answer of `show` may print of its inlined meaning. A
    // limit that the request sets, not a count of a list the answer holds.
    "Show.budget",
    "ShowOutcome.population",
    "ShowReply.population",
    // The shared outcome of `unused`: the number of declarations that it judged.
    "UnusedOutcome.population",
    "UnusedReply.population",
    // The depth of the call chain that a request asks for: a limit that the request sets, not a count of a list the answer holds.
    "Uses.depth",
    // The identifier population selected by uses.
    "UsesOutcome.population",
    "UsesReply.population",
    "Whole.population",
];
