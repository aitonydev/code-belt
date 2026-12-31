// A browser or a worker resolves a server transport to this file. It fails when it is loaded, so a bundle
// that would start a process fails in the build and not on a visitor's machine. It exports the names of
// the real transports, typed `never`, so that the importing file still compiles.
const unavailable = (): never => {
  throw new Error("@ait/sdk/transport/spawn and /serve run only where a process can start (Bun).");
};

export const bunRunner: never = unavailable();
export const spawnClient: never = unavailable();
export const serveLayer: never = unavailable();
