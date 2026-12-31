import { /*@makeStore-app-import*/makeStore, Cache } from '@core/index'; // @r:M01#2

export function run(): string {
  const store = /*@makeStore-app-call*/makeStore(); // @r:M01#2
  const cache = new Cache();
  return store./*@store-snapshot-app*/snapshot() + cache./*@cache-snapshot-app*/snapshot();
}
