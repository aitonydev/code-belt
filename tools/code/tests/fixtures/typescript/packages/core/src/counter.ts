export class Counter { // @d:T09
  count = 0; // @d:T10

  increment(): void { // @d:T11
    this.count += 1; // @r:T10
  }

  static create(): Counter { // @d:T12 @r:T09
    return new Counter(); // @r:T09
  }

  get value(): number { // @d:T13
    return this.count; // @r:T10
  }

  set value(next: number) { // @d:T13
    this.count = next; // @r:T10
  }
}
