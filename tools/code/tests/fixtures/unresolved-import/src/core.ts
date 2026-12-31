import type { Shape } from './shape';

export function greet(name: string, shape?: Shape): string {
  return shape?.loud ? `HI ${name}` : `hi ${name}`;
}
