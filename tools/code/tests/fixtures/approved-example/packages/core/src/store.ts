export interface Snapshotter {
  /*@decl-iface-snapshot*/snapshot(): string;
}

export class Store implements Snapshotter {
  /*@decl-store-snapshot*/snapshot(): string {
    return 'store';
  }
}

/** makeStore builds a Store. (mention in a comment is not a reference) */
export function /*@decl-makeStore*/makeStore(): Store { // @d:M01#2
  return new Store();
}
