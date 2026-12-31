import { parse } from '@fix/core/parse'; // @r:T15#1

export const asNumber = parse('42'); // @r:T15
export const asText = parse(7); // @r:T15
