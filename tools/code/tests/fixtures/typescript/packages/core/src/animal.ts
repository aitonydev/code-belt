export abstract class Animal { // @d:T30
  abstract speak(): string; // @d:T14
}

export class Dog extends Animal { // @r:T30 @i:T30=Dog
  override speak(): string { // @i:T14
    return 'woof';
  }
}
