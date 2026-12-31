export interface Config { // @d:T18
  a: number;
}

export interface Config { // @d:T18
  b: string;
}

export function tag(label: string): string { // @d:T19
  return tag.prefix + label; // @r:T19
}

export namespace tag { // @d:T19
  export const prefix = '#';
}
