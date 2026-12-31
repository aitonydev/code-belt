export function identity<T>(value: T): T { // @d:T20
  return value;
}

export function seedOnly(): string { // @d:T27
  return 'only the unowned script uses this';
}

export function genOnly(): string { // @d:T29
  return 'only the generated file uses this';
}
