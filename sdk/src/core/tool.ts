// What the generator writes for one tool, as data: its contract identity, the words that follow its
// name on a command line, the endings and exit codes each operation may have, and the schema of its
// reply. A transport reads this table; it holds no rule of the tool.
import type { Schema } from "effect";

/** The request and the result of each operation of a tool, by the operation's key. */
export type Calls = Record<
  string,
  {
    readonly request: unknown;
    readonly result: { readonly kind: string };
    /** The command-line options beside the request, by name, with the values the contract allows. */
    readonly options: Readonly<Record<string, string | number | undefined>>;
  }
>;

export interface OperationData<Result> {
  /** The words after the tool's name that select the operation on a command line. */
  readonly words: ReadonlyArray<string>;
  /** The names of the options that sit beside the request on the command line (`--sessions`). */
  readonly options: ReadonlyArray<string>;
  /** The kinds of outcome the operation declares; any other kind is an invalid reply. */
  readonly endings: ReadonlyArray<string>;
  /** Exit codes for endings whose process status differs from the tool's default table. */
  readonly exitCodes?: Readonly<Record<string, ReadonlyArray<number>>>;
  /** A repeated call of the operation changes nothing, so a transport may retry it. */
  readonly idempotent: boolean;
  /** The reply envelope of the command line: protocol, contract identity and the result. */
  readonly reply: Schema.Decoder<{ readonly contract: string; readonly result: unknown }>;
  /** Phantom: the type of the result a caller receives. Never read. */
  readonly result?: Result;
}

/** How a caller decodes `describe --json`: the fields of the host, then the section that the tool adds. */
export interface DescriptionData<Description> {
  /** The key of the tool's own section in the answer. */
  readonly section: string;
  /** The fields of the host; a key it does not name is the section's. */
  readonly reply: Schema.Decoder<{ readonly identity?: string | undefined }>;
  /** The section. */
  readonly schema: Schema.Decoder<unknown>;
  /** Phantom: the type of the whole answer. Never read. */
  readonly answer?: Description;
}

export interface Tool<C extends Calls, Description = unknown> {
  readonly tool: string;
  readonly identity: string;
  readonly exitCodes: Readonly<Record<string, ReadonlyArray<number>>>;
  /** Present when the tool declares what `describe` adds beside the fields of the host. */
  readonly description?: DescriptionData<Description>;
  readonly operations: { readonly [K in keyof C]: OperationData<C[K]["result"]> };
}
