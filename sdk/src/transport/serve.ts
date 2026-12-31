// One long-lived `<tool> serve`, spoken to in plain JSON-RPC lines on its standard input and output
// (the JSON-RPC surface of `serve`, design 2 §2). It gives an Effect RPC client the same group that the
// generated `<Tool>Rpcs` declares, at about a thousandth of the cost of a process for each call.
//
// Before the first call the transport asks `contract/id` and compares the answer with the identity this
// package was generated from; another identity fails the layer with `Stale`, so no call reaches a host
// that would answer another contract.
import { Effect, Layer, Option, Schema, Stream } from "effect";
import { RpcClient, RpcClientError, RpcSerialization } from "effect/rpc";
import type { RpcMessage } from "effect/rpc";
import { InvalidReply, ReplyTooLarge, Stale, Unreachable } from "../core/errors.ts";
import type { Calls, Tool } from "../core/tool.ts";

export interface ServeOptions {
  readonly binary?: string | undefined;
  readonly cwd?: string | undefined;
  readonly env?: Readonly<Record<string, string | undefined>> | undefined;
  /** Also serve the operations that change something (`serve --allow-changes`). */
  readonly allowChanges?: boolean | undefined;
}

// The bound is on wire bytes before the line ending. The Effect decoder counts string units.
const MAX_REPLY_BYTES = 32 * 1024 * 1024;
const NEWLINE = 10;

class ReplyLine {
  readonly #decoder = new TextDecoder();
  #bytes = 0;
  #text = "";

  get pending(): boolean {
    return this.#bytes > 0;
  }

  append(bytes: Uint8Array): void {
    const room = MAX_REPLY_BYTES - this.#bytes;
    if (room < 0) return;
    this.#text += this.#decoder.decode(bytes.subarray(0, room), { stream: true });
    this.#bytes += bytes.length;
  }

  finish(): { text: string; oversized: boolean } {
    const frame = { text: this.#text + this.#decoder.decode(), oversized: this.#bytes > MAX_REPLY_BYTES };
    this.#text = "";
    this.#bytes = 0;
    return frame;
  }
}

/** Drain oversized lines through their newline so the next response can still be read. */
async function* linesOf(stream: ReadableStream<Uint8Array>) {
  const line = new ReplyLine();
  for await (const chunk of stream) {
    let start = 0;
    for (let end = chunk.indexOf(NEWLINE); end >= 0; end = chunk.indexOf(NEWLINE, start)) {
      line.append(chunk.subarray(start, end));
      yield line.finish();
      start = end + 1;
    }
    line.append(chunk.subarray(start));
  }
  if (line.pending) yield line.finish();
}

const readHeader = Schema.decodeUnknownOption(
  Schema.fromJsonString(Schema.Struct({ id: Schema.Union([Schema.String, Schema.Number]) })),
);

/** The native serve envelope writes its ID before the result or error. */
function oversizedReplyId(text: string): Option.Option<string | number> {
  const payload = text.search(/,"(?:result|error)":/u);
  if (payload === -1) return Option.none();
  return Option.map(readHeader(text.slice(0, payload) + "}"), ({ id }) => id);
}

function failedReply(requestId: string | number, error: InvalidReply | ReplyTooLarge): RpcMessage.FromServerEncoded {
  return { _tag: "Exit", requestId, exit: { _tag: "Failure", cause: [{ _tag: "Fail", error }] } };
}

const CONTRACT_ID = '{"jsonrpc":"2.0","id":"ait-contract-id","method":"contract/id"}\n';

/** The identity that a running `serve` reports, or what it said instead. */
const identityOf = (line: string): string => {
  const message: unknown = JSON.parse(line);
  const result = typeof message === "object" && message !== null && "result" in message ? message.result : undefined;
  const identity = typeof result === "object" && result !== null && "identity" in result ? result.identity : undefined;
  return typeof identity === "string" ? identity : "none: the host answers no contract/id";
};

/**
 * The RPC protocol and serialization of one tool's `serve`, as a layer. The process starts when the layer
 * is built and ends with its scope, and its children with it.
 */
export const serveLayer = <C extends Calls>(tool: Tool<C>, options: ServeOptions = {}) => {
  const binary = options.binary ?? tool.tool;
  const argv = [binary, "serve", ...(options.allowChanges === true ? ["--allow-changes"] : [])];
  const serialization = RpcSerialization.layerNdJsonRpc({ controlMessages: false, maxBufferSize: MAX_REPLY_BYTES });
  const protocol = Layer.effect(
    RpcClient.Protocol,
    Effect.gen(function* () {
      const codec = yield* RpcSerialization.RpcSerialization;
      return yield* RpcClient.Protocol.make(
        Effect.fnUntraced(function* (write, _ids) {
          const child = yield* Effect.acquireRelease(
            Effect.try({
              try: () =>
                Bun.spawn(argv, {
                  ...(options.cwd === undefined ? {} : { cwd: options.cwd }),
                  ...(options.env === undefined ? {} : { env: options.env }),
                  stdin: "pipe",
                  stdout: "pipe",
                  stderr: "ignore",
                }),
              catch: (cause) =>
                new Unreachable({ tool: tool.tool, reason: cause instanceof Error ? cause.message : String(cause) }),
            }),
            // The child is killed whatever the close of its input says: a child that has already gone refuses it.
            (started) =>
              Effect.tryPromise(async () => void (await started.stdin.end())).pipe(
                Effect.ignore,
                Effect.andThen(Effect.sync(() => started.kill())),
              ),
          );
          const lines = linesOf(child.stdout)[Symbol.asyncIterator]();
          const first = yield* Effect.tryPromise({
            try: async () => {
              await child.stdin.write(CONTRACT_ID);
              return lines.next();
            },
            catch: (cause) => new Unreachable({ tool: tool.tool, reason: String(cause) }),
          });
          if (first.done === true) {
            return yield* new Unreachable({ tool: tool.tool, reason: "serve ended before it answered contract/id" });
          }
          if (first.value.oversized) {
            return yield* new ReplyTooLarge({ tool: tool.tool, maxBytes: MAX_REPLY_BYTES });
          }
          const actual = identityOf(first.value.text);
          if (actual !== tool.identity) return yield* new Stale({ tool: tool.tool, expected: tool.identity, actual });
          const parser = codec.makeUnsafe();
          const clients = new Map<string | number, number>();
          const deliver = (message: RpcMessage.FromServerEncoded) => {
            if (!("requestId" in message)) return Effect.void;
            const client = clients.get(message.requestId);
            if (client === undefined) return Effect.void;
            if (message._tag === "Exit") clients.delete(message.requestId);
            return write(client, message);
          };
          const oversized = (text: string) => {
            const id = oversizedReplyId(text);
            if (Option.isSome(id)) {
              return deliver(failedReply(id.value, new ReplyTooLarge({ tool: tool.tool, maxBytes: MAX_REPLY_BYTES })));
            }
            const error = new InvalidReply({ tool: tool.tool, reason: "oversized serve reply has no request ID" });
            return Effect.forEach([...clients.keys()], (key) => deliver(failedReply(key, error)), { discard: true });
          };
          yield* Stream.fromAsyncIterable({ [Symbol.asyncIterator]: () => lines }, (cause) => cause).pipe(
            Stream.runForEach((line) =>
              line.oversized
                ? oversized(line.text)
                : Effect.forEach(
                    parser.decode(`${line.text}\n`) as ReadonlyArray<RpcMessage.FromServerEncoded>,
                    deliver,
                    { discard: true },
                  ),
            ),
            Effect.forkScoped,
          );
          return {
            send: (clientId, request) =>
              Effect.tryPromise({
                try: async () => {
                  if (request._tag === "Interrupt") {
                    if (!clients.delete(request.requestId)) return;
                    await child.stdin.write(
                      JSON.stringify({ jsonrpc: "2.0", method: "$/cancelRequest", params: { id: request.requestId } }) +
                        "\n",
                    );
                    return;
                  }
                  if (request._tag === "Request") clients.set(request.id, clientId);
                  const line = parser.encode(request);
                  if (line !== undefined) await child.stdin.write(line);
                },
                catch: (cause) =>
                  new RpcClientError.RpcClientError({
                    reason: new RpcClientError.RpcClientDefect({ message: "the write to serve failed", cause }),
                  }),
              }),
            supportsAck: false,
            supportsTransferables: false,
            codecFor: codec.codecFor,
          };
        }),
      );
    }),
  );
  return protocol.pipe(Layer.provideMerge(serialization));
};
