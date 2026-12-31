import { /*@makeStore-alias-import*/makeStore as build } from '@core/index'; // @r:M01#2 @a:M01=build

const method = 'snapshot';
export const viaString = (/*@makeStore-alias-call*/build() as unknown as Record<string, () => string>)[/*@store-snapshot-dynamic*/method](); // @a:M01=build
export const handlers = { /*@makeStore-key-app*/makeStore: 'not a call' }; // @o:M01#2
