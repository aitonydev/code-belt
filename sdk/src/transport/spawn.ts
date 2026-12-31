// A process for each call: `<tool> <operation words> --request - --json --contract <identity>`. This is
// the one place of the package that starts a process for a call.
import { Effect } from "effect";
import { call, type CallOf, type CallOptions } from "../core/call.ts";
import { describe } from "../core/describe.ts";
import { Unreachable } from "../core/errors.ts";
import type { Finished, Job, Runner } from "../core/runner.ts";
import type { Calls, DescriptionData, Tool } from "../core/tool.ts";

/** The runner that starts a process with `Bun.spawn` and ends it when the call is interrupted. */
export const bunRunner: Runner = {
  run: (job: Job) =>
    Effect.tryPromise({
      try: async (signal): Promise<Finished> => {
        const child = Bun.spawn([...job.argv], {
          ...(job.cwd === undefined ? {} : { cwd: job.cwd }),
          ...(job.env === undefined ? {} : { env: job.env }),
          stdin: "pipe",
          stdout: "pipe",
          stderr: "pipe",
          ...(job.timeoutMs === undefined ? {} : { timeout: job.timeoutMs }),
          signal,
        });
        // A skewed host may close its input before it reads it; its reply is still drained.
        let inputClosed = false;
        try {
          await child.stdin.write(job.stdin);
          await child.stdin.end();
        } catch {
          inputClosed = true;
        }
        const [stdout, , exit] = await Promise.all([
          new Response(child.stdout).text(),
          new Response(child.stderr).text(),
          child.exited,
        ]);
        return { stdout, exit, inputClosed };
      },
      catch: (cause) =>
        new Unreachable({ tool: job.argv[0] ?? "", reason: cause instanceof Error ? cause.message : String(cause) }),
    }),
};

/** `query-events` is `queryEvents`. */
export type Camel<S extends string> = S extends `${infer Head}-${infer Tail}` ? `${Head}${Capitalize<Camel<Tail>>}` : S;
export const camel = (key: string): string => key.replace(/-([a-z0-9])/g, (_, letter: string) => letter.toUpperCase());

/** One function for each operation of a tool, named in lower camel case, each of which starts a process. */
export type SpawnOperations<C extends Calls> = {
  readonly [K in keyof C & string as Camel<K>]: (
    request: C[K]["request"],
    options?: CallOf<C, K>,
  ) => Promise<C[K]["result"]>;
};

/** `describe`, for a tool whose contract declares the answer of `describe`: its operation list, build and what is lacking. */
export type SpawnDescribe<Description> = unknown extends Description
  ? unknown
  : { readonly describe: (options?: CallOptions) => Promise<Description> };

export type SpawnClient<C extends Calls, Description = unknown> = SpawnOperations<C> & SpawnDescribe<Description>;

/** The calls of a tool as Promise functions. A failure of the call rejects with its tagged error. */
export const spawnClient = <C extends Calls, Description = unknown>(
  tool: Tool<C, Description>,
  options: CallOptions = {},
  runner: Runner = bunRunner,
): SpawnClient<C, Description> => {
  const operations = Object.fromEntries(
    Object.keys(tool.operations).map((key) => [
      camel(key),
      (request: unknown, own: CallOf<C, keyof C & string> = {}) =>
        Effect.runPromise(
          call(runner, tool, key as keyof C & string, request as C[keyof C & string]["request"], {
            ...options,
            ...own,
          }),
        ),
    ]),
  );
  const described =
    tool.description === undefined
      ? {}
      : {
          describe: (own: CallOptions = {}) =>
            Effect.runPromise(
              describe(runner, tool as Tool<C, Description> & { readonly description: DescriptionData<Description> }, {
                ...options,
                ...own,
              }),
            ),
        };
  return { ...operations, ...described } as SpawnClient<C, Description>;
};
