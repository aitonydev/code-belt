import { Schema } from "effect";

/** Whole numbers of zero or more. */
export const Count = Schema.Number.pipe(Schema.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)));

const UTC = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/;
/** An instant as UTC milliseconds. */
export const Instant = Schema.String.pipe(Schema.check(v.regex(UTC),
  v.transform((text) => Date.parse(text)),
  Schema.isFinite(),));

/** A dispatch has both its instants or neither. */
export const Dispatch = Schema.Struct({ startedAt: Schema.optional(Schema.String), endedAt: Schema.optional(Schema.String) }).pipe(Schema.check(v.check((d) => (d.startedAt == null) === (d.endedAt == null), "both instants or neither"),));

export const WithDefault = Schema.Struct({ gaps: v.optional(Schema.mutable(Schema.Array(Schema.String)), []) });
