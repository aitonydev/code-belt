import { greet } from './named'; // @r:T01
import { parse } from './parse'; // @r:T15#1
import { identity } from './generic'; // @r:T20

export function selfOnly(): number { // @d:T24
  return 2;
}

export function runPipeline(raw: string): string { // @d:T22
  const n = parse(raw) + selfOnly(); // @r:T15 @r:T24
  const kept = identity(n); // @r:T20
  return greet(String(kept)); // @r:T01
}
