// The complete answer of a call, or an error: what a one-file script reads. A script that never
// looks at a verdict stops here instead of reading a partial answer as a whole one.
import { Schema } from "effect";
import { InvalidReply } from "./errors.ts";

/** Part of the answer could not be examined. `partial` holds what was found. */
export class Incomplete extends Schema.TaggedError<Incomplete>()("Incomplete", {
  call: Schema.String,
  partial: Schema.Unknown,
  gaps: Schema.Array(Schema.Unknown),
  /** The call changed files before it ended incomplete. */
  written: Schema.Boolean,
}) {
  override get message(): string {
    const state = this.written ? "; the files WERE changed" : "";
    const listed = this.gaps.slice(0, 5).map((gap) => `\n  ${shown(gap)}`);
    const more = this.gaps.length > 5 ? `\n  and ${this.gaps.length - 5} more` : "";
    return `${this.call}: incomplete, ${this.gaps.length} gaps${state}; read error.partial and error.gaps:${listed.join("")}${more}`;
  }
}

/** The tool would not do what was asked. Nothing was changed. */
export class Refused extends Schema.TaggedError<Refused>()("Refused", {
  call: Schema.String,
  refusal: Schema.Unknown,
}) {
  override get message(): string {
    return `${this.call}: refused: ${shown(this.refusal)}`;
  }
}

/** Something the operation needs is not installed; `missing` names it and how to get it. */
export class Unavailable extends Schema.TaggedError<Unavailable>()("Unavailable", {
  call: Schema.String,
  missing: Schema.Unknown,
}) {
  override get message(): string {
    return `${this.call}: unavailable: ${shown(this.missing)}`;
  }
}

/** The call was stopped before it ended. */
export class Cancelled extends Schema.TaggedError<Cancelled>()("Cancelled", { call: Schema.String }) {
  override get message(): string {
    return `${this.call}: cancelled`;
  }
}

/** The answer is complete and does not meet the expectation of the request; `value` holds it. */
export class ExpectationNotMet extends Schema.TaggedError<ExpectationNotMet>()("ExpectationNotMet", {
  call: Schema.String,
  value: Schema.Unknown,
}) {
  override get message(): string {
    return `${this.call}: the expectation is not met`;
  }
}

const shown = (wire: unknown): string => (JSON.stringify(wire) ?? "").slice(0, 400);

/** The value of an answered outcome of `Result`. */
export type Complete<Result> = Result extends { readonly kind: "answered"; readonly value: infer Value }
  ? Value
  : never;

interface Ending {
  readonly kind: string;
  readonly value?: unknown;
  readonly coverage?: { readonly gaps?: ReadonlyArray<unknown> } | undefined;
  readonly refusal?: unknown;
  readonly missing?: unknown;
}

const written = (value: unknown): boolean =>
  typeof value === "object" && value !== null && "effected" in value && value.effected === "applied";

/** The error of an ending that is not a complete, expected answer. */
const failure = (tool: string, call: string, ending: Ending) => {
  switch (ending.kind) {
    case "incomplete":
      return new Incomplete({
        call,
        partial: ending.value,
        gaps: ending.coverage?.gaps ?? [],
        written: written(ending.value),
      });
    case "refused":
      return new Refused({ call, refusal: ending.refusal });
    case "unavailable":
      return new Unavailable({ call, missing: ending.missing });
    case "cancelled":
      return new Cancelled({ call });
    default:
      return new InvalidReply({ tool, reason: `${call}: ${shown(ending)}` });
  }
};

/**
 * The value of a complete answer. `met` is false when the process said that the answer does not
 * meet the expectation of the request.
 */
export const complete = <Result extends { readonly kind: string }>(
  tool: string,
  call: string,
  outcome: Result,
  met: boolean,
): Complete<Result> => {
  const ending: Ending = outcome;
  if (ending.kind !== "answered") throw failure(tool, call, ending);
  if (!met) throw new ExpectationNotMet({ call, value: ending.value });
  return ending.value as Complete<Result>;
};
