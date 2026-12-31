import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { test, type TestContext } from "node:test";
import { fileURLToPath } from "node:url";

const recipe = fileURLToPath(new URL("./node-inspector.ts", import.meta.url));
const codeBelt = process.env["CODE_BELT_BIN"] ?? "";
assert(isAbsolute(codeBelt), "set CODE_BELT_BIN to an absolute path to code-belt");

function cmd(tool: string, args: readonly string[], cwd: string) {
  const result = spawnSync(tool, args, { cwd, env: {}, encoding: "utf8", timeout: 10_000, maxBuffer: 64 * 1024 });
  assert.ifError(result.error);
  assert.equal(result.signal, null);
  return result;
}

function runRecipe(cwd: string, ...args: string[]) {
  return cmd(
    process.execPath,
    ["--experimental-strip-types", "--experimental-default-type=module", recipe, ...args],
    cwd,
  );
}

function fixture(context: TestContext) {
  const cwd = mkdtempSync(join(tmpdir(), "code-belt-node-inspector-"));
  context.after(() => rmSync(cwd, { recursive: true }));
  const prepared = runRecipe(cwd, "prepare");
  assert.equal(prepared.status, 0, prepared.stderr);
  return cwd;
}

function importCapture(cwd: string) {
  const answer = cmd(
    codeBelt,
    ["probe-runtime", "capture.json", "sample", "--source-root", "/owned-sample", "--watch", "subtotal", "--json"],
    cwd,
  );
  assert.equal(answer.status, 2, answer.stderr);
  assert.doesNotMatch(answer.stdout, /"10"/);
  const outcome: unknown = JSON.parse(answer.stdout);
  return outcome;
}

function replaceSample(cwd: string) {
  writeFileSync(
    join(cwd, "score.mjs"),
    'import { writeFileSync } from "node:fs";\nwriteFileSync("unexpected-program-run", "executed");\n',
  );
}

await test("hits the exact owned source and imports its stop without executing the replacement file", (context) => {
  const cwd = fixture(context);
  const inspected = runRecipe(cwd, "run", "--line", "3");
  assert.equal(inspected.status, 0, inspected.stderr);

  const capturePath = join(cwd, "capture.json");
  const capture = readFileSync(capturePath, "utf8");
  const retained: unknown = JSON.parse(capture);
  const digest = createHash("sha256")
    .update(readFileSync(join(cwd, "score.mjs")))
    .digest("hex");
  assert.equal(statSync(capturePath).mode & 0o777, 0o600);
  assert.partialDeepStrictEqual(retained, {
    sample: {
      start_debugging: { snapshot: { locals: { subtotal: "10" } } },
      recipeEvidence: {
        source: "score.mjs",
        sha256: digest,
        result: 15,
        exitCode: 0,
        breakpointRemoved: true,
        sessionDisconnected: true,
      },
    },
  });

  replaceSample(cwd);
  assert.partialDeepStrictEqual(importCapture(cwd), {
    kind: "incomplete",
    value: {
      current: {
        end: "unknown",
        sites: [
          {
            requested: { file: "score.mjs", line: 3 },
            bound: { file: "score.mjs", line: 3 },
            observation: {
              kind: "hit",
              actual: { file: "score.mjs", line: 3 },
              caller: { file: "score.mjs", line: 7 },
              locals: ["recorded"],
            },
          },
        ],
      },
      limits: ["source_and_artifact_identity_unverified"],
    },
    coverage: { population: 1, gaps: [{ run: "current", at: null, reason: "exit_unknown" }] },
  });
  assert(!existsSync(join(cwd, "unexpected-program-run")));
  assert.equal(readFileSync(capturePath, "utf8"), capture);
});

await test("imports an out-of-range request as unbound after the sample process exits", (context) => {
  const cwd = fixture(context);
  const inspected = runRecipe(cwd, "run", "--line", "99");
  assert.equal(inspected.status, 0, inspected.stderr);
  const requested = { file: "score.mjs", line: 99 };
  assert.partialDeepStrictEqual(importCapture(cwd), {
    kind: "incomplete",
    value: { current: { end: "normal_exit", sites: [{ requested, bound: null, observation: { kind: "unbound" } }] } },
    coverage: { population: 1, gaps: [{ run: "current", at: requested, reason: "unbound" }] },
  });
});

await test("refuses changed sample bytes before executing them or publishing a capture", (context) => {
  const cwd = fixture(context);
  replaceSample(cwd);
  const inspected = runRecipe(cwd, "run", "--line", "3");
  assert.equal(inspected.status, 1);
  assert.match(inspected.stderr, /stale sample/);
  assert(!existsSync(join(cwd, "capture.json")));
  assert(!existsSync(join(cwd, "unexpected-program-run")));
});

await test("refuses a breakpoint moved from the requested line", (context) => {
  const cwd = fixture(context);
  const inspected = runRecipe(cwd, "run", "--line", "5");
  assert.equal(inspected.status, 1);
  assert.match(inspected.stderr, /moved the requested breakpoint from line 5 to 7/);
  assert(!existsSync(join(cwd, "capture.json")));
});
