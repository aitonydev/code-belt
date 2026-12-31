import { greet } from '../packages/core/src/named'; // @r:T01
import { identity } from '../packages/core/src/generic'; // @r:T20

export const seeded = identity(greet('seed')); // @r:T20 @r:T01
import { seedOnly } from '../packages/core/src/generic'; // @r:T27
export const seededTwo = seedOnly(); // @r:T27
