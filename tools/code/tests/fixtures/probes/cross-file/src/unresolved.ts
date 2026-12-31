import { readJson as decode } from "../lib/missing";
export const config = (text: string) => decode(text) as { port: number };
