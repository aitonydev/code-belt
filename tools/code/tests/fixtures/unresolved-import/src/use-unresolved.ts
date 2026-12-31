import { named } from '@fix/missing';
import defaulted from '@fix/missing/default';
import * as spaced from '@fix/missing/space';
import { alias as aliased } from '@fix/missing/alias';

export const a = named(1);
export const b = defaulted(2);
export const c = spaced.space(3);
export const d = aliased(4);
