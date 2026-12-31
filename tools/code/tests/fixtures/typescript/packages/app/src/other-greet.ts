// A second function named greet, in another scope. Nothing in this file refers to the core greet.
function greet(who: string): string { // @o:T01
  return `hi ${who}`;
}

export const local = greet('fay'); // @o:T01
export const label = 'greet';
