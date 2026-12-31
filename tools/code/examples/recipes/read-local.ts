import { constants, openSync, closeSync, fstatSync, readSync } from "node:fs";

// Only caller-supplied paths are read. Do not execute an adapter or follow a
// path from its report. Bound the read even if a file grows while it is open.
export function readLocal(path: string, maxMiB: number) {
  const fd = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const info = fstatSync(fd);
    if (!info.isFile() || info.size > maxMiB * 1024 * 1024)
      throw Error("Expected a regular file within the size limit.");
    const bytes = Buffer.alloc(info.size + 1);
    let offset = 0;
    while (offset < bytes.length) {
      const count = readSync(fd, bytes, offset, bytes.length - offset, null);
      if (!count) break;
      offset += count;
    }
    if (offset !== info.size) throw Error("File size changed.");
    return bytes.subarray(0, offset);
  } finally {
    closeSync(fd);
  }
}
