import { readJson as decode, readText } from "../lib/decode";
type Config = { port: number };
export const config = (text: string) => decode(text) as Config;
export const label = (text: string) => readText(text) as string;
export function local(decode: () => unknown) {
  return decode() as Config;
}
