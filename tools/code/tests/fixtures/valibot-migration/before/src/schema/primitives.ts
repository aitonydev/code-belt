import * as v from "valibot";

export const Id = v.string();
export const Score = v.number();
export const Flag = v.boolean();
export const Anything = v.unknown();
export const Nothing = v.null();

/** A closed set of words. */
export const Status = v.picklist(["open", "closed", "stale"]);
export const Kind = v.literal("answered");

export const Place = v.object({ file: v.string(), line: v.number(), text: v.string() });
/** Loose on purpose in Valibot: unknown keys are kept. */
export const Tool = v.looseObject({ name: v.string(), version: v.string() });

export const Tags = v.array(v.string());
export const Grid = v.array(v.array(v.number()));
export const Lookup = v.record(v.string(), v.number());

export const Maybe = v.optional(v.string());
export const Nullable = v.nullable(v.number());
export const Either = v.nullish(v.string());

export const Reply = v.union([
  v.object({ kind: v.literal("answered"), value: Place }),
  v.object({ kind: v.literal("refused"), reason: v.string() }),
]);
export const Tagged = v.variant("kind", [
  v.object({ kind: v.literal("a"), a: v.number() }),
  v.object({ kind: v.literal("b"), b: v.string() }),
]);

export interface Tree {
  readonly name: string;
  readonly children: readonly Tree[];
}
export const TreeSchema: v.GenericSchema<Tree> = v.object({
  name: v.string(),
  children: v.array(v.lazy(() => TreeSchema)),
});
