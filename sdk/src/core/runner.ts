// What starts a process. The default is in `transport/spawn`; a caller with a memory or time budget
// supplies its own (ait-docs does), and a test supplies a fake.
import type { Effect } from "effect";
import type { Unreachable } from "./errors.ts";

export interface Job {
  readonly argv: ReadonlyArray<string>;
  readonly stdin: string;
  readonly cwd?: string | undefined;
  readonly env?: Readonly<Record<string, string | undefined>> | undefined;
  readonly timeoutMs?: number | undefined;
}

export interface Finished {
  readonly stdout: string;
  readonly exit: number;
  /** The process closed its input before it read the request. */
  readonly inputClosed: boolean;
}

export interface Runner {
  readonly run: (job: Job) => Effect.Effect<Finished, Unreachable>;
}
