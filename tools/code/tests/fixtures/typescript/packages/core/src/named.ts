/** greet says hello. The word greet in this comment is not a reference. */
export function greet(name: string): string { // @d:T01
  return `hello ${name}`;
}
