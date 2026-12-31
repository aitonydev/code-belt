export async function loadLazy(): Promise<string> {
  const { lazyThing } = await import('@alias/lazy'); // @r:T21
  return lazyThing(); // @r:T21
}
