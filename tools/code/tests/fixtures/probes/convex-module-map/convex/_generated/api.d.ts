import type * as alpha from "../alpha.js";
import type * as beta from "../beta.js";
import type { ApiFromModules } from "convex/server";
declare const fullApi: ApiFromModules<{
  alpha: typeof alpha;
  beta: typeof beta;
}>;
