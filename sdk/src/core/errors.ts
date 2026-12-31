// The failures of making a call, as values. An operation's own refusals and gaps are not here: they are
// the endings of its outcome. Each error is a tagged class, so `Effect.catchTag("Stale", …)` names it.
import { Schema } from "effect";

/** The installed executable has another contract identity than this package was generated from. */
export class Stale extends Schema.TaggedError<Stale>()("Stale", {
  tool: Schema.String,
  expected: Schema.String,
  actual: Schema.String,
}) {
  override get message(): string {
    return `${this.tool}: the responding host has a different contract identity (expected ${this.expected}, got ${this.actual})`;
  }
}

/** The executable did not run, did not answer in time, or ended without a reply. */
export class Unreachable extends Schema.TaggedError<Unreachable>()("Unreachable", {
  tool: Schema.String,
  reason: Schema.String,
}) {
  override get message(): string {
    return `${this.tool}: ${this.reason}`;
  }
}

/** The executable answered, but not in the form its contract declares. */
export class InvalidReply extends Schema.TaggedError<InvalidReply>()("InvalidReply", {
  tool: Schema.String,
  reason: Schema.String,
}) {
  override get message(): string {
    return `${this.tool}: ${this.reason}`;
  }
}

/** The kept host's reply exceeded the transport's frame bound. */
export class ReplyTooLarge extends Schema.TaggedError<ReplyTooLarge>()("ReplyTooLarge", {
  tool: Schema.String,
  maxBytes: Schema.Number,
}) {
  override get message(): string {
    return `${this.tool}: the serve reply exceeds ${this.maxBytes} bytes; narrow the question and retry`;
  }
}

export type CallError = Stale | Unreachable | InvalidReply | ReplyTooLarge;
export const CallError = Schema.Union([Stale, Unreachable, InvalidReply, ReplyTooLarge]);
