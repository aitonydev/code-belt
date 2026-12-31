// Generated from the contract's operation list by ait-core. Do not edit; run cargo run --locked -p ait-test.
import { Rpc, RpcGroup } from "effect/rpc";
import { CallError } from "../../src/core/errors.ts";
import type { Tool } from "../../src/core/tool.ts";
import { AskSchema, CanDeleteManySchema, ChangeActionListSchema, ChangeActionSchema, ChangeApplySchema, ChangeBatchSchema, ChangeDeleteSchema, ChangeImportsSchema, ChangeMoveSchema, ChangeRecoverSchema, ChangeRenameSchema, ChangeReplaceSchema, ChangeRewriteFileSchema, ChangeRewriteSchema, FindSchema, MatchSchema, ProbeRuntimeSchema, ProbeSchema, ReachSchema, RefsSchema, SessionStatusSchema, SessionStopSchema, SetupSchema, ShowSchema, UnusedSchema, UsesSchema } from "./input/schemas.ts";
import { AskOutcomeSchema, AskReplySchema, CanDeleteManyOutcomeSchema, CanDeleteManyReplySchema, ChangeActionListOutcomeSchema, ChangeActionListReplySchema, ChangeActionOutcomeSchema, ChangeActionReplySchema, ChangeApplyOutcomeSchema, ChangeApplyReplySchema, ChangeBatchOutcomeSchema, ChangeBatchReplySchema, ChangeDeleteOutcomeSchema, ChangeDeleteReplySchema, ChangeImportsOutcomeSchema, ChangeImportsReplySchema, ChangeMoveOutcomeSchema, ChangeMoveReplySchema, ChangeRecoverOutcomeSchema, ChangeRecoverReplySchema, ChangeRenameOutcomeSchema, ChangeRenameReplySchema, ChangeReplaceOutcomeSchema, ChangeReplaceReplySchema, ChangeRewriteFileOutcomeSchema, ChangeRewriteFileReplySchema, ChangeRewriteOutcomeSchema, ChangeRewriteReplySchema, DescribeAnswerSchema, DescriptionSchema, FindOutcomeSchema, FindReplySchema, MatchOutcomeSchema, MatchReplySchema, ProbeOutcomeSchema, ProbeReplySchema, ProbeRuntimeOutcomeSchema, ProbeRuntimeReplySchema, ReachOutcomeSchema, ReachReplySchema, RefsOutcomeSchema, RefsReplySchema, SessionStatusOutcomeSchema, SessionStatusReplySchema, SessionStopOutcomeSchema, SessionStopReplySchema, SetupOutcomeSchema, SetupReplySchema, ShowOutcomeSchema, ShowReplySchema, UnusedOutcomeSchema, UnusedReplySchema, UsesOutcomeSchema, UsesReplySchema } from "./output/schemas.ts";
import type { Ask, AskOutcome, CanDeleteMany, CanDeleteManyOutcome, ChangeAction, ChangeActionList, ChangeActionListOutcome, ChangeActionOutcome, ChangeApply, ChangeApplyOutcome, ChangeBatch, ChangeBatchOutcome, ChangeDelete, ChangeDeleteOutcome, ChangeImports, ChangeImportsOutcome, ChangeMove, ChangeMoveOutcome, ChangeRecover, ChangeRecoverOutcome, ChangeRename, ChangeRenameOutcome, ChangeReplace, ChangeReplaceOutcome, ChangeRewrite, ChangeRewriteFile, ChangeRewriteFileOutcome, ChangeRewriteOutcome, DescribeAnswer, Description, Find, FindOutcome, Match, MatchOutcome, Probe, ProbeOutcome, ProbeRuntime, ProbeRuntimeOutcome, ProtocolError, Reach, ReachOutcome, Refs, RefsOutcome, SessionStatus, SessionStatusOutcome, SessionStop, SessionStopOutcome, Setup, SetupOutcome, Show, ShowOutcome, Unused, UnusedOutcome, Uses, UsesOutcome } from "./types.ts";

/** The request and the result of each operation, by its key. */
export type CodeBeltCalls = {
  "refs": { request: Refs; result: Extract<RefsOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: { "sessions"?: "call" | "kept" } };
  "can-delete-many": { request: CanDeleteMany; result: Extract<CanDeleteManyOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: { "sessions"?: "call" | "kept" } };
  "find": { request: Find; result: Extract<FindOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: { "sessions"?: "call" | "kept" } };
  "show": { request: Show; result: Extract<ShowOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: { "sessions"?: "call" | "kept" } };
  "unused": { request: Unused; result: Extract<UnusedOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: { "sessions"?: "call" | "kept" } };
  "change-rename": { request: ChangeRename; result: Extract<ChangeRenameOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: { "sessions"?: "call" | "kept" } };
  "change-move": { request: ChangeMove; result: Extract<ChangeMoveOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "change-apply": { request: ChangeApply; result: Extract<ChangeApplyOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "change-recover": { request: ChangeRecover; result: Extract<ChangeRecoverOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "change-replace": { request: ChangeReplace; result: Extract<ChangeReplaceOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "change-batch": { request: ChangeBatch; result: Extract<ChangeBatchOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "change-rewrite": { request: ChangeRewrite; result: Extract<ChangeRewriteOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "change-rewrite-file": { request: ChangeRewriteFile; result: Extract<ChangeRewriteFileOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "change-list": { request: ChangeActionList; result: Extract<ChangeActionListOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "change-action": { request: ChangeAction; result: Extract<ChangeActionOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "change-imports": { request: ChangeImports; result: Extract<ChangeImportsOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "change-delete": { request: ChangeDelete; result: Extract<ChangeDeleteOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "uses": { request: Uses; result: Extract<UsesOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: { "sessions"?: "call" | "kept" } };
  "match": { request: Match; result: Extract<MatchOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "probe": { request: Probe; result: Extract<ProbeOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: { "sessions"?: "call" | "kept" } };
  "probe-runtime": { request: ProbeRuntime; result: Extract<ProbeRuntimeOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" }> | ProtocolError; options: Record<string, never> };
  "reach": { request: Reach; result: Extract<ReachOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: { "sessions"?: "call" | "kept" } };
  "ask": { request: Ask; result: Extract<AskOutcome, { kind: "answered" | "incomplete" | "refused" | "cancelled" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "session-status": { request: SessionStatus; result: Extract<SessionStatusOutcome, { kind: "answered" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "session-stop": { request: SessionStop; result: Extract<SessionStopOutcome, { kind: "answered" | "incomplete" | "refused" | "unavailable" }> | ProtocolError; options: Record<string, never> };
  "setup": { request: Setup; result: Extract<SetupOutcome, { kind: "answered" | "refused" }> | ProtocolError; options: Record<string, never> };
};

/** What `describe --json` answers: the fields of the host, and the section `evidence`. */
export type CodeBeltDescription = Description & { readonly evidence: DescribeAnswer };

/** The contract of `code-belt` as data: what a transport needs to call it. */
export const codeBelt: Tool<CodeBeltCalls, CodeBeltDescription> = {
  tool: "code-belt",
  identity: "ait.contract/1:2419cd87998092e91b61896bee0db58e266affdf7f780298520818741d6e1413",
  exitCodes: {"answered":[0,1],"cancelled":[130],"incomplete":[2],"protocol_error":[64],"refused":[3],"unavailable":[4]},
  description: { section: "evidence", reply: DescriptionSchema, schema: DescribeAnswerSchema },
  operations: {
    "refs": { words: ["refs"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: ["sessions"], reply: RefsReplySchema },
    "can-delete-many": { words: ["can-delete-many"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: ["sessions"], reply: CanDeleteManyReplySchema },
    "find": { words: ["find"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: ["sessions"], reply: FindReplySchema },
    "show": { words: ["show"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: ["sessions"], reply: ShowReplySchema },
    "unused": { words: ["unused"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: ["sessions"], reply: UnusedReplySchema },
    "change-rename": { words: ["change", "rename"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: ["sessions"], reply: ChangeRenameReplySchema },
    "change-move": { words: ["change", "move"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: [], reply: ChangeMoveReplySchema },
    "change-apply": { words: ["change", "apply"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: [], reply: ChangeApplyReplySchema },
    "change-recover": { words: ["change", "recover"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: [], reply: ChangeRecoverReplySchema },
    "change-replace": { words: ["change", "replace"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: false, options: [], reply: ChangeReplaceReplySchema },
    "change-batch": { words: ["change", "batch"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: false, options: [], reply: ChangeBatchReplySchema },
    "change-rewrite": { words: ["change", "rewrite"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: false, options: [], reply: ChangeRewriteReplySchema },
    "change-rewrite-file": { words: ["change", "rewrite-file"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: false, options: [], reply: ChangeRewriteFileReplySchema },
    "change-list": { words: ["change", "list"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: [], reply: ChangeActionListReplySchema },
    "change-action": { words: ["change", "action"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: [], reply: ChangeActionReplySchema },
    "change-imports": { words: ["change", "imports"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: [], reply: ChangeImportsReplySchema },
    "change-delete": { words: ["change", "delete"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: [], reply: ChangeDeleteReplySchema },
    "uses": { words: ["uses"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: ["sessions"], reply: UsesReplySchema },
    "match": { words: ["match"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: [], reply: MatchReplySchema },
    "probe": { words: ["probe"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: ["sessions"], reply: ProbeReplySchema },
    "probe-runtime": { words: ["probe-runtime"], endings: ["answered", "incomplete", "refused", "cancelled"], idempotent: true, options: [], reply: ProbeRuntimeReplySchema },
    "reach": { words: ["reach"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: ["sessions"], reply: ReachReplySchema },
    "ask": { words: ["ask"], endings: ["answered", "incomplete", "refused", "cancelled", "unavailable"], idempotent: true, options: [], exitCodes: {"incomplete":[2,3,4,130]}, reply: AskReplySchema },
    "session-status": { words: ["session", "status"], endings: ["answered", "unavailable"], idempotent: true, options: [], reply: SessionStatusReplySchema },
    "session-stop": { words: ["session", "stop"], endings: ["answered", "incomplete", "refused", "unavailable"], idempotent: true, options: [], reply: SessionStopReplySchema },
    "setup": { words: ["setup"], endings: ["answered", "refused"], idempotent: true, options: [], reply: SetupReplySchema },
  },
};

/** The operations of `code-belt` as an Effect RPC group; a transport that speaks RPC serves or calls it. */
export class CodeBeltRpcs extends RpcGroup.make(
  Rpc.make("refs", { payload: RefsSchema, success: RefsOutcomeSchema, error: CallError }),
  Rpc.make("can-delete-many", { payload: CanDeleteManySchema, success: CanDeleteManyOutcomeSchema, error: CallError }),
  Rpc.make("find", { payload: FindSchema, success: FindOutcomeSchema, error: CallError }),
  Rpc.make("show", { payload: ShowSchema, success: ShowOutcomeSchema, error: CallError }),
  Rpc.make("unused", { payload: UnusedSchema, success: UnusedOutcomeSchema, error: CallError }),
  Rpc.make("change-rename", { payload: ChangeRenameSchema, success: ChangeRenameOutcomeSchema, error: CallError }),
  Rpc.make("change-move", { payload: ChangeMoveSchema, success: ChangeMoveOutcomeSchema, error: CallError }),
  Rpc.make("change-apply", { payload: ChangeApplySchema, success: ChangeApplyOutcomeSchema, error: CallError }),
  Rpc.make("change-recover", { payload: ChangeRecoverSchema, success: ChangeRecoverOutcomeSchema, error: CallError }),
  Rpc.make("change-replace", { payload: ChangeReplaceSchema, success: ChangeReplaceOutcomeSchema, error: CallError }),
  Rpc.make("change-batch", { payload: ChangeBatchSchema, success: ChangeBatchOutcomeSchema, error: CallError }),
  Rpc.make("change-rewrite", { payload: ChangeRewriteSchema, success: ChangeRewriteOutcomeSchema, error: CallError }),
  Rpc.make("change-rewrite-file", { payload: ChangeRewriteFileSchema, success: ChangeRewriteFileOutcomeSchema, error: CallError }),
  Rpc.make("change-list", { payload: ChangeActionListSchema, success: ChangeActionListOutcomeSchema, error: CallError }),
  Rpc.make("change-action", { payload: ChangeActionSchema, success: ChangeActionOutcomeSchema, error: CallError }),
  Rpc.make("change-imports", { payload: ChangeImportsSchema, success: ChangeImportsOutcomeSchema, error: CallError }),
  Rpc.make("change-delete", { payload: ChangeDeleteSchema, success: ChangeDeleteOutcomeSchema, error: CallError }),
  Rpc.make("uses", { payload: UsesSchema, success: UsesOutcomeSchema, error: CallError }),
  Rpc.make("match", { payload: MatchSchema, success: MatchOutcomeSchema, error: CallError }),
  Rpc.make("probe", { payload: ProbeSchema, success: ProbeOutcomeSchema, error: CallError }),
  Rpc.make("probe-runtime", { payload: ProbeRuntimeSchema, success: ProbeRuntimeOutcomeSchema, error: CallError }),
  Rpc.make("reach", { payload: ReachSchema, success: ReachOutcomeSchema, error: CallError }),
  Rpc.make("ask", { payload: AskSchema, success: AskOutcomeSchema, error: CallError }),
  Rpc.make("session-status", { payload: SessionStatusSchema, success: SessionStatusOutcomeSchema, error: CallError }),
  Rpc.make("session-stop", { payload: SessionStopSchema, success: SessionStopOutcomeSchema, error: CallError }),
  Rpc.make("setup", { payload: SetupSchema, success: SetupOutcomeSchema, error: CallError }),
) {}
