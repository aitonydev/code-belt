import { greet } from "../src/api";
import { shared } from "../src/internal";

export const message = greet(String(shared));
