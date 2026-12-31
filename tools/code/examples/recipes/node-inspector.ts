import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { closeSync, constants, fstatSync, openSync, readSync, writeFileSync } from "node:fs";
import { Session, url as inspectorUrl, type Debugger, type Runtime } from "node:inspector/promises";
import { isDeepStrictEqual, parseArgs } from "node:util";

const sampleFile = "score.mjs";
const recordedFile = "/owned-sample/score.mjs";
const sampleBytes = Buffer.from(`function addBonus(base) {
  const subtotal = base * 2;
  return subtotal + 5;
}

export function run() {
  return addBonus(5);
}
`);

function readOwnedSample(): Buffer {
  const fd = openSync(sampleFile, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    assert(fstatSync(fd).isFile(), "score.mjs must be a regular file");
    const buffer = Buffer.alloc(sampleBytes.length + 1);
    const bytes = buffer.subarray(0, readSync(fd, buffer));
    assert(bytes.equals(sampleBytes), "stale sample: score.mjs differs from the prepared recipe");
    return bytes;
  } finally {
    closeSync(fd);
  }
}

function sha256(source: Buffer | string): string {
  return createHash("sha256").update(source).digest("hex");
}

type Site = { file: string; line: number };
type Hit = { actual: Site; caller: Site | undefined; subtotal: string | undefined };

function site({ lineNumber }: Debugger.Location): Site {
  return { file: recordedFile, line: lineNumber + 1 };
}

function numericSubtotal(properties: readonly Runtime.PropertyDescriptor[]): string | undefined {
  const property = properties.find(({ name, isOwn }) => name === "subtotal" && isOwn);
  const value: unknown = property?.value?.value;
  return typeof value === "number" && Number.isFinite(value) ? String(value) : undefined;
}

async function readStop(
  session: Session,
  stop: Debugger.PausedEventDataType,
  breakpointId: string,
  bound: Debugger.Location | undefined,
): Promise<Hit> {
  if (!bound) {
    await session.post("Debugger.resume");
    throw new Error("Inspector paused without an owned breakpoint binding");
  }
  const [frame, caller] = stop.callFrames;
  const owned = isDeepStrictEqual(stop.hitBreakpoints, [breakpointId]) && isDeepStrictEqual(frame?.location, bound);
  const local = owned ? frame?.scopeChain.find(({ type }) => type === "local") : undefined;
  const objectId = local?.object.objectId;
  const properties = objectId ? session.post("Runtime.getProperties", { objectId, ownProperties: true }) : undefined;

  // Same-thread Inspector requests must be sent before yielding from the pause callback.
  const [reply] = await Promise.all([properties, session.post("Debugger.resume")]);
  assert(owned && frame, "Inspector paused outside the exact owned breakpoint");
  return {
    actual: site(frame.location),
    caller: caller?.location.scriptId === bound.scriptId ? site(caller.location) : undefined,
    subtotal: numericSubtotal(reply?.result ?? []),
  };
}

function hasSampleEntry(module: unknown): module is { run: () => unknown } {
  return typeof module === "object" && module !== null && "run" in module && typeof module.run === "function";
}

async function observe(session: Session, bytes: Buffer, requested: number) {
  // Import the verified bytes themselves so a later path replacement cannot change what runs.
  const sampleUrl = `data:text/javascript;base64,${bytes.toString("base64")}`;
  const scripts: string[] = [];
  session.on("Debugger.scriptParsed", ({ params }) => {
    if (params.url === sampleUrl) scripts.push(params.scriptId);
  });
  await session.post("Debugger.enable");
  const sample: unknown = await import(sampleUrl);
  const [scriptId] = scripts;
  assert(scripts.length === 1 && scriptId !== undefined, "Inspector did not identify one owned script");
  const { scriptSource } = await session.post("Debugger.getScriptSource", { scriptId });
  const digest = sha256(scriptSource);
  assert.equal(digest, sha256(bytes), "Inspector's loaded source differs from the prepared sample");

  const { breakpointId, locations } = await session.post("Debugger.setBreakpointByUrl", {
    url: sampleUrl,
    lineNumber: requested - 1,
  });
  const [bound] = locations;
  assert(locations.length <= 1, "Inspector returned ambiguous breakpoint bindings");
  if (bound) {
    assert.equal(bound.scriptId, scriptId, "Inspector bound the breakpoint to a different script");
    const actual = bound.lineNumber + 1;
    assert.equal(actual, requested, `Inspector moved the requested breakpoint from line ${requested} to ${actual}`);
  }
  assert(hasSampleEntry(sample), "the owned sample must export run");

  const stops: Promise<Hit>[] = [];
  session.on("Debugger.paused", ({ params }) => {
    stops.push(readStop(session, params, breakpointId, bound));
  });
  const result: unknown = sample.run();
  const [hit] = await Promise.all(stops);
  assert.equal(stops.length, bound ? 1 : 0, "expected exactly one stop at the bound breakpoint");
  assert.equal(result, 15, "unexpected sample result");
  await session.post("Debugger.removeBreakpoint", { breakpointId });
  return { digest, result, hit };
}

function retainedReplies(requested: number, hit: Hit | undefined, exitCode: number) {
  const breakpoint = { success: true, file: recordedFile, line: requested, verified: false };
  if (!hit) {
    return {
      set_breakpoint: breakpoint,
      start_debugging: {
        success: true,
        state: "stopped",
        exitCode,
        unhitBreakpoints: [{ file: recordedFile, line: requested, verified: false }],
      },
    };
  }
  const binding = { ...breakpoint, verified: true, verifiedBy: "adapter" };
  const local = hit.subtotal;
  return {
    set_breakpoint: binding,
    list_breakpoints: { success: true, breakpoints: [binding] },
    start_debugging: {
      success: true,
      state: "paused",
      data: { reason: "breakpoint" },
      location: hit.actual,
      snapshot: {
        frames: hit.caller ? [hit.actual, hit.caller] : [hit.actual],
        locals: local === undefined ? {} : { subtotal: local },
      },
    },
    get_local_variables: {
      success: true,
      frame: hit.actual,
      variables:
        local === undefined ? [] : [{ name: "subtotal", value: local, variablesReference: 0, expandable: false }],
    },
  };
}

async function run(requested: number) {
  assert.equal(inspectorUrl(), undefined, "run without Node's network Inspector flags");
  const bytes = readOwnedSample();
  const session = new Session();
  session.connect();
  let inspection: Awaited<ReturnType<typeof observe>>;
  try {
    inspection = await observe(session, bytes, requested);
  } finally {
    session.disconnect();
  }
  readOwnedSample();
  const { digest, result, hit } = inspection;
  process.once("exit", (exitCode) => {
    if (exitCode !== 0) return;
    const capture = {
      sample: {
        ...retainedReplies(requested, hit, exitCode),
        recipeEvidence: {
          source: sampleFile,
          sha256: digest,
          result,
          exitCode,
          breakpointRemoved: true,
          sessionDisconnected: true,
        },
      },
    };
    writeFileSync("capture.json", `${JSON.stringify(capture, null, 2)}\n`, { flag: "wx", mode: 0o600 });
  });
}

async function main() {
  const { positionals, values } = parseArgs({ allowPositionals: true, options: { line: { type: "string" } } });
  const [action] = positionals;
  assert.equal(positionals.length, 1, "use prepare or run --line NUMBER");
  if (action === "prepare") {
    assert.equal(values.line, undefined, "prepare takes no line");
    writeFileSync(sampleFile, sampleBytes, { flag: "wx", mode: 0o600 });
    return;
  }
  assert.equal(action, "run", "use prepare or run --line NUMBER");
  assert(values.line && /^[1-9][0-9]{0,3}$/.test(values.line), "give a one-based line from 1 to 9999");
  await run(Number(values.line));
}

try {
  await main();
} catch (error) {
  console.error(error instanceof Error ? error.message : error);
  process.exitCode = 1;
}
