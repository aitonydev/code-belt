import { greet as hello } from '@alias/named'; // @r:T01 @a:T01=hello

export const aliased = hello('carl'); // @a:T01=hello
