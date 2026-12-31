export { greet } from './named'; // @r:T01
export { greet as salute } from './named'; // @r:T01 @a:T01=salute
export * from './star';
export { default as makeWidget } from './default-export'; // @r:T02 @a:T02=default#1
export { runPipeline } from './pipeline'; // @r:T22
export type { Shape } from './shapes'; // @r:T05
