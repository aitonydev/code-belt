import * as Named from '@alias/named';

export const viaNamespace = Named.greet('dee'); // @r:T01
const { greet: borrowed } = Named; // @r:T01 @a:T01=borrowed
export const viaDestructure = borrowed('eve'); // @a:T01=borrowed
