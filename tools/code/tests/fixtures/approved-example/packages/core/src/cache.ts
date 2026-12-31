import type { Snapshotter } from './store';

export class Cache implements Snapshotter {
  /*@decl-cache-snapshot*/snapshot(): string {
    return 'cache';
  }
}

export function warm(c: Cache): string {
  return c./*@cache-snapshot-1*/snapshot();
}
