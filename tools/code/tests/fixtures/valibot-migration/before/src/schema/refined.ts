import * as v from "valibot";

/** Whole numbers of zero or more. */
export const Count = v.pipe(v.number(), v.integer(), v.minValue(0));

const UTC = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/;
/** An instant as UTC milliseconds. */
export const Instant = v.pipe(
  v.string(),
  v.regex(UTC),
  v.transform((text) => Date.parse(text)),
  v.finite(),
);

/** A dispatch has both its instants or neither. */
export const Dispatch = v.pipe(
  v.object({ startedAt: v.optional(v.string()), endedAt: v.optional(v.string()) }),
  v.check((d) => (d.startedAt == null) === (d.endedAt == null), "both instants or neither"),
);

export const WithDefault = v.object({ gaps: v.optional(v.array(v.string()), []) });
