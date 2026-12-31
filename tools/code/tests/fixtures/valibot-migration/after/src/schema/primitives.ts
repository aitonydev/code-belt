import { Schema } from "effect";

export const Id = Schema.String;
export const Score = Schema.Number;
export const Flag = Schema.Boolean;
export const Anything = Schema.Unknown;
export const Nothing = Schema.Null;

/** A closed set of words. */
export const Status = Schema.Literals(["open", "closed", "stale"]);
export const Kind = Schema.Literal("answered");

export const Place = Schema.Struct({ file: Schema.String, line: Schema.Number, text: Schema.String });
/** Loose on purpose in Valibot: unknown keys are kept. */
export const Tool = Schema.Struct({ name: Schema.String, version: Schema.String });

export const Tags = Schema.mutable(Schema.Array(Schema.String));
export const Grid = Schema.mutable(Schema.Array(Schema.mutable(Schema.Array(Schema.Number))));
export const Lookup = Schema.Record(Schema.String, Schema.Number);

export const Maybe = Schema.optional(Schema.String);
export const Nullable = Schema.NullOr(Schema.Number);
export const Either = Schema.optional(Schema.NullOr(Schema.String));

export const Reply = Schema.Union([
  Schema.Struct({ kind: Schema.Literal("answered"), value: Place }),
  Schema.Struct({ kind: Schema.Literal("refused"), reason: Schema.String }),
]);
export const Tagged = Schema.Union([
  Schema.Struct({ kind: Schema.Literal("a"), a: Schema.Number }),
  Schema.Struct({ kind: Schema.Literal("b"), b: Schema.String }),
]);

export interface Tree {
  readonly name: string;
  readonly children: readonly Tree[];
}
export const TreeSchema: Schema.Codec<Tree> = Schema.Struct({
  name: Schema.String,
  children: Schema.mutable(Schema.Array(Schema.suspend(() => TreeSchema))),
});
