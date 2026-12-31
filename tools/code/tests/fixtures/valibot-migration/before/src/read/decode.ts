import * as v from "valibot";
import { Place, Reply, Status, Tagged, Tool, TreeSchema } from "../schema/primitives.ts";
import { Count, Dispatch, Instant, WithDefault } from "../schema/refined.ts";

export function readPlace(input: unknown) {
  const parsed = v.safeParse(Place, input);
  return parsed.success ? parsed.output : null;
}

export function readReply(input: unknown) {
  const parsed = v.safeParse(Reply, input);
  if (!parsed.success) return { kind: "unreadable" as const };
  return parsed.output;
}

export const mustPlace = (input: unknown) => v.parse(Place, input);
export const isPlace = (input: unknown) => v.is(Place, input);

const output = <A>(parsed: { success: true; output: A } | { success: false }) => (parsed.success ? parsed.output : null);
export const readStatus = (input: unknown) => output(v.safeParse(Status, input));
export const readTagged = (input: unknown) => output(v.safeParse(Tagged, input));
export const readTool = (input: unknown) => output(v.safeParse(Tool, input));
export const readTree = (input: unknown) => output(v.safeParse(TreeSchema, input));
export const readCount = (input: unknown) => output(v.safeParse(Count, input));
export const readInstant = (input: unknown) => output(v.safeParse(Instant, input));
export const readDispatch = (input: unknown) => output(v.safeParse(Dispatch, input));
export const readWithDefault = (input: unknown) => output(v.safeParse(WithDefault, input));
