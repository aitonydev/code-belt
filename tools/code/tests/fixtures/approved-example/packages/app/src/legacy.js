// @ts-check
import { /*@makeStore-js-import*/makeStore } from '@core/index'; // @r:M01#2

/** @returns {string} */
export function legacy() {
  return /*@makeStore-js-call*/makeStore()./*@store-snapshot-js*/snapshot(); // @r:M01#2
}
