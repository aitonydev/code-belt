import { greet, salute } from '@fix/core'; // @r:T01 @a:T01=salute

export function welcome(): string {
  return greet('ann') + salute('bob'); // @r:T01 @a:T01=salute
}

export function welcomeTwice(): string {
  return greet('a') + greet('b'); // @r:T01
}
