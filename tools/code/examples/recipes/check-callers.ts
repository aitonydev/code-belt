// Check possible callers against incoming calls and print one missing call site.
// bun check-callers.ts path#Name path#Caller [path#Caller ...] [--project DIR]
import { parseArgs } from "node:util";
import {
  codeBelt,
  type CodeBeltCalls,
  type Refs,
  type RefsAnswer,
  type Span,
  type UsedSymbol,
  type UsesAnswer,
} from "../../../../sdk/generated/code/index.ts";
import { Incomplete, scriptClient, type ScriptClient } from "../../../../sdk/src/transport/script.ts";

type Client = Pick<ScriptClient<CodeBeltCalls>, "refs" | "uses">;
type SymbolSelector = Extract<Refs["target"], { kind: "symbol" }>;
type Question = "refs" | "uses";
type Coordinates = { file: string; line: number; column: number };
type ScopedGap =
  | { question: Question; selector: string; kind: "incomplete"; gaps: ReadonlyArray<unknown> }
  | { question: "uses"; selector: string; kind: "snapshot_changed"; snapshot: string }
  | ({ question: "uses"; selector: string; kind: "unresolved_target" } & Coordinates);

const select = (text: string): SymbolSelector => {
  const [file, name, extra] = text.split("#");
  if (!file || !name || extra !== undefined) throw new Error(`give a symbol as path#Name: ${text}`);
  return { kind: "symbol", file, name: name.split(".") };
};

const scoped = async <Value>(
  question: Question,
  selector: string,
  call: () => Promise<Value>,
): Promise<{ value: Value } | { gap: ScopedGap }> => {
  try {
    return { value: await call() };
  } catch (error) {
    if (!(error instanceof Incomplete)) throw error;
    return { gap: { question, selector, kind: "incomplete", gaps: error.gaps } };
  }
};

// Both operations report one-based source coordinates on the same snapshot.
const site = ({ file, start }: Span): string => JSON.stringify([file, start.line, start.column]);

const coordinates = ({ file, start }: Span): Coordinates => ({ file, line: start.line, column: start.column });

const targetMatch = (targets: readonly UsedSymbol[], declarations: ReadonlySet<string>) => {
  if (!targets.length || targets.some((target) => target.kind === "workspace_target")) return "unresolved";
  const matches = targets.some(
    (target) =>
      target.kind === "workspace" && target.symbol.declarations.some(({ span }) => declarations.has(site(span))),
  );
  if (!matches) return "other";
  return targets.length === 1 ? "matches" : "unresolved";
};

const unlistedCalls = (outgoing: UsesAnswer, declarations: ReadonlySet<string>, listed: ReadonlySet<string>) =>
  outgoing.uses
    .filter(({ reference }) => !listed.has(site(reference.span)))
    .map(({ reference, targets }) => ({ span: reference.span, target: targetMatch(targets, declarations) }));

const usesAt = async (
  client: Client,
  caller: string,
  snapshot: string,
): Promise<{ value: UsesAnswer } | { gap: ScopedGap }> => {
  const answer = await scoped("uses", caller, () => client.uses({ target: select(caller), usage: "call" }));
  if ("gap" in answer) return answer;
  const outgoing = answer.value;
  if (!("uses" in outgoing)) throw new Error(`expected a symbol answer for ${caller}`);
  if (outgoing.snapshot !== snapshot) {
    return { gap: { question: "uses", selector: caller, kind: "snapshot_changed", snapshot: outgoing.snapshot } };
  }
  return { value: outgoing };
};

const compare = async (client: Client, incoming: RefsAnswer, callers: readonly string[]) => {
  const declarations = new Set(incoming.symbol.declarations.map(({ span }) => site(span)));
  const listed = new Set(incoming.references.map(({ span }) => site(span)));
  const missing = new Map<string, { caller: string } & Coordinates>();
  const gaps: ScopedGap[] = [];
  let checkedCallers = 0;
  for (const caller of callers) {
    const answer = await usesAt(client, caller, incoming.snapshot);
    if ("gap" in answer) {
      gaps.push(answer.gap);
      continue;
    }
    checkedCallers++;
    const absent = unlistedCalls(answer.value, declarations, listed);
    const unresolved = absent.find(({ target }) => target === "unresolved");
    if (unresolved) {
      gaps.push({ question: "uses", selector: caller, kind: "unresolved_target", ...coordinates(unresolved.span) });
    }
    for (const { span } of absent.filter(({ target }) => target === "matches")) {
      missing.set(site(span), { caller, ...coordinates(span) });
    }
  }
  return { checkedCallers, gaps, missingCalls: missing.size, firstMissingCall: missing.values().next().value ?? null };
};

const checkCallers = async (client: Client, target: string, callers: readonly string[]) => {
  const scope = { target, callers };
  const incoming = await scoped("refs", target, () => client.refs({ target: select(target), usage: "call" }));
  if ("gap" in incoming) {
    return {
      ...scope,
      status: "inconclusive",
      snapshot: null,
      checkedCallers: 0,
      incomingCalls: null,
      missingCalls: null,
      firstMissingCall: null,
      gaps: [incoming.gap],
    };
  }
  const found = incoming.value;
  if (!("references" in found)) throw new Error(`expected a symbol answer for ${target}`);
  const compared = await compare(client, found, callers);
  const status =
    compared.missingCalls > 0 ? "contradicted" : compared.gaps.length ? "inconclusive" : "no_contradiction_seen";
  return { ...scope, status, snapshot: found.snapshot, incomingCalls: found.references.length, ...compared };
};

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { project: { type: "string", default: "." } },
});
const [target, ...callers] = positionals;
if (target === undefined || callers.length === 0) throw new Error("give a target and at least one possible caller");
const report = await checkCallers(scriptClient(codeBelt, { cwd: values.project }), target, [...new Set(callers)]);
console.log(JSON.stringify(report));
if (report.gaps.length > 0) process.exitCode = 2;
else if (report.status === "contradicted") process.exitCode = 1;
