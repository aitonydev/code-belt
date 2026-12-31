import { Counter } from '@alias/counter'; // @r:T09

export function useCounter(): number {
  const counter: Counter = Counter.create(); // @r:T09 @r:T12
  counter.increment(); // @r:T11
  counter.value = 5; // @r:T13
  counter['increment'](); // @l:T11
  const key = 'increment'; // @l:T11
  (counter as unknown as Record<string, () => void>)[key]();
  return counter.value + counter.count; // @r:T13 @r:T10
}
