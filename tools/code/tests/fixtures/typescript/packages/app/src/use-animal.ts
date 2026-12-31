import { Animal, Dog } from '@alias/animal'; // @r:T30

export function chorus(): string {
  const pet: Animal = new Dog(); // @r:T30
  return pet.speak(); // @r:T14
}
