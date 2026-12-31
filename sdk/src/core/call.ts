// One call of one operation through a runner: the request goes in as JSON, the reply envelope comes
// back, and its identity, exit code and shape are checked before the caller sees the outcome.
import { Effect, Exit, Schema } from "effect";
import { InvalidReply, Stale, type CallError } from "./errors.ts";
import type { Runner } from "./runner.ts";
import type { Calls, Tool } from "./tool.ts";

export interface CallOptions {
  readonly binary?: string | undefined;
  readonly cwd?: string | undefined;
  readonly env?: Readonly<Record<string, string | undefined>> | undefined;
  readonly timeoutMs?: number | undefined;
}

/** The options of one call of the operation `K`: the process's, and the command-line options its contract declares. */
export type CallOf<C extends Calls, K extends keyof C> = CallOptions & { readonly host?: C[K]["options"] | undefined };

/** `--name value` for each option that the call sets, or the name of one that the operation does not declare. */
const hostArguments = (
  declared: ReadonlyArray<string>,
  host: Readonly<Record<string, string | number | undefined>>,
): string[] | string => {
  const set = Object.entries(host).filter((entry): entry is [string, string | number] => entry[1] !== undefined);
  const unknown = set.find(([name]) => !declared.includes(name));
  return unknown === undefined ? set.flatMap(([name, value]) => [`--${name}`, String(value)]) : unknown[0];
};

export const call = <C extends Calls, K extends keyof C & string>(
  runner: Runner,
  tool: Tool<C>,
  key: K,
  request: C[K]["request"],
  options: CallOf<C, K> = {},
): Effect.Effect<C[K]["result"], CallError> =>
  Effect.gen(function* () {
    const operation = tool.operations[key];
    const serialized = JSON.stringify(request);
    if (serialized === undefined) {
      return yield* new InvalidReply({ tool: tool.tool, reason: "the request has no JSON representation" });
    }
    const hosted = hostArguments(operation.options, options.host ?? {});
    if (typeof hosted === "string") {
      return yield* new InvalidReply({
        tool: tool.tool,
        reason: `${tool.tool} ${operation.words.join(" ")} declares no option ${hosted}`,
      });
    }
    const finished = yield* runner.run({
      argv: [
        options.binary ?? tool.tool,
        ...operation.words,
        ...hosted,
        "--request",
        "-",
        "--json",
        "--contract",
        tool.identity,
      ],
      stdin: serialized,
      cwd: options.cwd,
      env: options.env,
      timeoutMs: options.timeoutMs,
    });
    const named = `${tool.tool} ${operation.words.join(" ")}`;
    const parsed = yield* Effect.try({
      try: () => JSON.parse(finished.stdout) as unknown,
      catch: () => new InvalidReply({ tool: tool.tool, reason: `${named} gave no JSON reply (exit ${finished.exit})` }),
    });
    const reply = Schema.decodeUnknownExit(operation.reply)(parsed, { onExcessProperty: "error" });
    if (Exit.isFailure(reply)) {
      return yield* new InvalidReply({
        tool: tool.tool,
        reason: `${named} gave an invalid contract reply (exit ${finished.exit})`,
      });
    }
    if (reply.value.contract !== tool.identity) {
      return yield* new Stale({ tool: tool.tool, expected: tool.identity, actual: reply.value.contract });
    }
    const kind = (reply.value.result as { readonly kind: string }).kind;
    const exitCodes = operation.exitCodes?.[kind] ?? tool.exitCodes[kind];
    if (!exitCodes?.includes(finished.exit)) {
      return yield* new InvalidReply({ tool: tool.tool, reason: `invalid exit ${finished.exit} for ${kind}` });
    }
    if (finished.inputClosed && kind !== "protocol_error") {
      return yield* new InvalidReply({ tool: tool.tool, reason: "the host did not read the request" });
    }
    if (kind !== "protocol_error" && !operation.endings.includes(kind)) {
      return yield* new InvalidReply({ tool: tool.tool, reason: `the host returned an undeclared ending: ${kind}` });
    }
    // The generated table ties `reply` and `endings` to the result type of the operation.
    return reply.value.result as C[K]["result"];
  });
