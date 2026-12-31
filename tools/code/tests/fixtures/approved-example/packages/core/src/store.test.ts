import { /*@makeStore-test-import*/makeStore } from './store'; // @r:M01#2

const s = /*@makeStore-test-call*/makeStore(); // @r:M01#2
if (s./*@store-snapshot-test*/snapshot() !== 'store') throw new Error('bad');
export const mock = { /*@makeStore-key*/makeStore: () => null }; // @o:M01#2
