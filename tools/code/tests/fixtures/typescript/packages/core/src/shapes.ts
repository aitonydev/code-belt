export interface Shape { // @d:T05
  area(): number; // @d:T06
}

export class Square implements Shape { // @d:T07 @r:T05 @i:T05=Square
  constructor(private readonly side: number) {}
  area(): number { // @i:T06
    return this.side * this.side;
  }
}

export class Circle implements Shape { // @d:T08 @r:T05 @i:T05=Circle
  constructor(private readonly radius: number) {}
  area(): number { // @i:T06
    return Math.PI * this.radius * this.radius;
  }
}
