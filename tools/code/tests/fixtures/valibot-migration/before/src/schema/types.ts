import * as v from "valibot";
import { Place, Status } from "./primitives.ts";

export type PlaceValue = v.InferOutput<typeof Place>;
export type StatusValue = v.InferOutput<typeof Status>;
export type Row = { readonly place: v.InferOutput<typeof Place>; readonly status: v.InferOutput<typeof Status> };
