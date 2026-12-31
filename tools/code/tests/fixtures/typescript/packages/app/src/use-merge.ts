import { tag, type Config } from '@alias/merge'; // @r:T19 @r:T18

export const config: Config = { a: 1, b: 'two' }; // @r:T18
export const tagged = tag('x') + tag.prefix; // @r:T19
