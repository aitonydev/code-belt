import { Schema } from "effect";
import { Place, Status } from "./primitives.ts";

export type PlaceValue = Schema.Schema.Type<typeof Place>;
export type StatusValue = Schema.Schema.Type<typeof Status>;
export type Row = { readonly place: Schema.Schema.Type<typeof Place>; readonly status: Schema.Schema.Type<typeof Status> };
