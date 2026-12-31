import { Level } from '@alias/level'; // @r:T16

export const high = Level.High; // @r:T16 @r:T17

export function isHigh(level: Level): boolean { // @r:T16
  return level === Level.High; // @r:T16 @r:T17
}
