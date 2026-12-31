export function parse(input: string): number; // @d:T15
export function parse(input: number): string; // @d:T15
export function parse(input: string | number): number | string { // @d:T15
  return typeof input === 'string' ? Number(input) : String(input);
}
