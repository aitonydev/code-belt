// The client of a one-file script: each call returns the complete answer as a Promise, and every
// other ending rejects (core/complete.ts). A process for each call, as in `spawn.ts`.
import { Effect } from "effect";
import { call, type CallOptions } from "../core/call.ts";
import { complete, type Complete } from "../core/complete.ts";
import type { Runner } from "../core/runner.ts";
import type { Calls, Tool } from "../core/tool.ts";
import { bunRunner, camel, type Camel } from "./spawn.ts";

export { Incomplete } from "../core/complete.ts";

/** Where and how each process starts, and the command-line options of every call that declares them. */
export type ScriptOptions<C extends Calls> = CallOptions & { readonly host?: C[keyof C]["options"] | undefined };

export type ScriptClient<C extends Calls> = {
  readonly [K in keyof C & string as Camel<K>]: (request: C[K]["request"]) => Promise<Complete<C[K]["result"]>>;
};

/** The options of the client that the operation declares. */
const declaredOf = (declared: ReadonlyArray<string>, host: object): Record<string, string | number | undefined> =>
  Object.fromEntries(Object.entries(host).filter(([name]) => declared.includes(name)));

export const scriptClient = <C extends Calls>(
  tool: Tool<C>,
  options: ScriptOptions<C> = {},
  runner: Runner = bunRunner,
): ScriptClient<C> => {
  const operation = (key: keyof C & string) => async (request: C[typeof key]["request"]) => {
    const declared = tool.operations[key];
    let met = true;
    // The exit code alone says whether an expectation was met: its first code is the plain answer.
    const seen: Runner = {
      run: (job) =>
        runner.run(job).pipe(
          Effect.tap((finished) =>
            Effect.sync(() => {
              met = finished.exit === tool.exitCodes["answered"]?.[0];
            }),
          ),
        ),
    };
    const host = declaredOf(declared.options, options.host ?? {}) as C[typeof key]["options"];
    const outcome = await Effect.runPromise(call(seen, tool, key, request, { ...options, host }));
    return complete(tool.tool, `${tool.tool} ${declared.words.join(" ")}`, outcome, met);
  };
  return Object.fromEntries(Object.keys(tool.operations).map((key) => [camel(key), operation(key)])) as ScriptClient<C>;
};
