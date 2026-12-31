import { greet, runPipeline } from '@fix/core'; // @r:T01 @r:T22
import { testOnly } from '@alias/unused'; // @r:T25

export function testGreet(): boolean {
  return greet('t') === 'hello t' && runPipeline('1').length > 0 && testOnly() === 3; // @r:T01 @r:T22 @r:T25
}
