// `<tool> describe --json` through a runner: what the executable offers and what this machine lacks
// for it. The fields of the host and the tool's own section are decoded with the schemas that the
// contract generated, and the answer must come from the contract this package was generated from.
import { Effect, Exit, Schema } from "effect";
import { InvalidReply, Stale, type CallError } from "./errors.ts";
import type { CallOptions } from "./call.ts";
import type { Runner } from "./runner.ts";
import type { Calls, DescriptionData, Tool } from "./tool.ts";

export const describe = <C extends Calls, Description>(
  runner: Runner,
  tool: Tool<C, Description> & { readonly description: DescriptionData<Description> },
  options: CallOptions = {},
): Effect.Effect<Description, CallError> =>
  Effect.gen(function* () {
    const { section, reply, schema } = tool.description;
    const finished = yield* runner.run({
      argv: [options.binary ?? tool.tool, "describe", "--json"],
      stdin: "",
      cwd: options.cwd,
      env: options.env,
      timeoutMs: options.timeoutMs,
    });
    const fault = (reason: string) => new InvalidReply({ tool: tool.tool, reason: `${tool.tool} describe ${reason}` });
    if (finished.exit !== 0) return yield* fault(`ended with exit ${finished.exit}`);
    const parsed = yield* Effect.try({
      try: () => JSON.parse(finished.stdout) as unknown,
      catch: () => fault("gave no JSON reply"),
    });
    const host = Schema.decodeUnknownExit(reply)(parsed);
    const own = Schema.decodeUnknownExit(schema)((parsed as Record<string, unknown> | null)?.[section]);
    if (Exit.isFailure(host) || Exit.isFailure(own)) return yield* fault("gave an invalid reply");
    if (host.value.identity !== tool.identity) {
      return yield* new Stale({ tool: tool.tool, expected: tool.identity, actual: host.value.identity ?? "none" });
    }
    return { ...host.value, [section]: own.value } as Description;
  });
