// Read-only reconciliation of independently keyed, versioned reader observations.
// bun check-migration.ts expected.json observations.json before-artifact after-artifact
import { createHash } from "node:crypto";
import { readLocal } from "./read-local.ts";
import { Schema } from "effect";

const label = /^[a-zA-Z][a-zA-Z0-9_.-]{0,95}$/;
const digest = Schema.String.check(Schema.isPattern(/^[0-9a-f]{64}$/));
const record = Schema.Struct({
  id: Schema.String.check(Schema.isPattern(label)),
  values: Schema.Record(Schema.String, Schema.String).check(Schema.isMinProperties(1)),
});
const rows = Schema.Array(record).check(Schema.isMaxLength(10000));
const run = Schema.Struct({ before: digest, after: digest, observations: rows });
const directions = ["old-old", "old-new", "new-old", "new-new", "rollback"];
const strict = { onExcessProperty: "error" } as const;
type Row = typeof record.Type;

function different(expected: Row, actual: Row) {
  const fields = Object.keys(expected.values).filter(
    (key) => !Object.hasOwn(actual.values, key) || actual.values[key] !== expected.values[key],
  );
  if (Object.keys(actual.values).some((key) => !Object.hasOwn(expected.values, key))) fields.push("<unexpected field>");
  return fields;
}

function keyOf(expected: unknown) {
  const requested = Schema.decodeUnknownSync(rows)(expected, strict);
  const key = new Map(requested.map((item) => [item.id, item]));
  if (key.size !== requested.length || directions.some((id) => !key.has(id)))
    throw Error("Expected one row for each direction and unique case IDs.");
  for (const row of requested) {
    if (Object.keys(row.values).some((name) => !label.test(name))) throw Error("Use short public field labels.");
  }
  return key;
}

export function compare(expected: unknown, observed: unknown, before: string, after: string) {
  const key = keyOf(expected);
  const result = Schema.decodeUnknownSync(run)(observed, strict);
  if (result.before !== before || result.after !== after)
    return { decision: "unknown", reason: "artifact_mismatch" } as const;
  const seen = new Set<string>();
  const failures = new Map<string, Set<string>>();
  const duplicates = new Set<string>();
  let unexpected = 0;
  for (const item of result.observations) {
    const wanted = key.get(item.id);
    if (!wanted) {
      unexpected++;
      continue;
    }
    if (seen.has(item.id)) duplicates.add(item.id);
    seen.add(item.id);
    const fields = different(wanted, item);
    if (fields.length) {
      const mismatch = failures.get(item.id) ?? new Set<string>();
      for (const field of fields) mismatch.add(field);
      failures.set(item.id, mismatch);
    }
  }
  const missing = [...key.keys()].filter((id) => !seen.has(id));
  const failed = Array.from(failures, ([id, fields]) => ({ id, fields: [...fields].sort() }));
  const passed = [...seen].filter((id) => !duplicates.has(id) && !failures.has(id)).length;
  const decision = failed.length ? "mismatch" : missing.length || duplicates.size || unexpected ? "unknown" : "matched";
  return {
    decision,
    before,
    after,
    required: key.size,
    passed,
    failed,
    missing,
    duplicates: [...duplicates],
    unexpected,
  } as const;
}

const sha = (path: string) => createHash("sha256").update(readLocal(path, 8)).digest("hex");
const json = (path: string): unknown =>
  JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(readLocal(path, 8)));

if (import.meta.main) {
  const [key, observations, before, after, ...extra] = process.argv.slice(2);
  if (!key || !observations || !before || !after || extra.length) {
    console.error("Usage: bun check-migration.ts expected.json observations.json before-artifact after-artifact");
    process.exitCode = 64;
  } else {
    try {
      const report = compare(json(key), json(observations), sha(before), sha(after));
      console.log(JSON.stringify(report));
      process.exitCode = report.decision === "matched" ? 0 : report.decision === "mismatch" ? 1 : 2;
    } catch {
      // Files, decoded values and schema errors can contain customer data.
      console.log(JSON.stringify({ decision: "unknown", reason: "invalid_input" }));
      process.exitCode = 2;
    }
  }
}
