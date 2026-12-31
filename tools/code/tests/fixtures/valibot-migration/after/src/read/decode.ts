import { Schema } from "effect";
import { Place, Reply, Status, Tagged, Tool, TreeSchema } from "../schema/primitives.ts";
import { Count, Dispatch, Instant, WithDefault } from "../schema/refined.ts";

export function readPlace(input: unknown) {
  const parsed = safeParse(Place, input);
  return parsed.success ? parsed.output : null;
}

export function readReply(input: unknown) {
  const parsed = safeParse(Reply, input);
  if (!parsed.success) return { kind: "unreadable" as const };
  return parsed.output;
}

export const mustPlace = (input: unknown) => Schema.decodeUnknownSync(Place)(input);
export const isPlace = (input: unknown) => Schema.is(Place)(input);

const output = <A>(parsed: { success: true; output: A } | { success: false }) => (parsed.success ? parsed.output : null);
export const readStatus = (input: unknown) => output(safeParse(Status, input));
export const readTagged = (input: unknown) => output(safeParse(Tagged, input));
export const readTool = (input: unknown) => output(safeParse(Tool, input));
export const readTree = (input: unknown) => output(safeParse(TreeSchema, input));
export const readCount = (input: unknown) => output(safeParse(Count, input));
export const readInstant = (input: unknown) => output(safeParse(Instant, input));
export const readDispatch = (input: unknown) => output(safeParse(Dispatch, input));
export const readWithDefault = (input: unknown) => output(safeParse(WithDefault, input));
