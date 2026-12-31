import type { Shape } from '@alias/shapes'; // @r:T05
import { Square, Circle } from '@alias/shapes'; // @r:T07 @r:T08

export function totalArea(shapes: Shape[]): number { // @r:T05
  return shapes.reduce((sum, shape) => sum + shape.area(), 0); // @r:T06
}

export const total = totalArea([new Square(2), new Circle(1)]); // @r:T07 @r:T08
