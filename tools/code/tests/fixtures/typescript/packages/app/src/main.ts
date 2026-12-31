import { runPipeline } from '@fix/core'; // @r:T22

export function main(): string {
  return runPipeline('3'); // @r:T22
}
