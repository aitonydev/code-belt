// A compact view of a retained Code Belt reach result.
// Keep the source file for complete evidence. Never treat the sample as the population.
import { createHash } from "node:crypto";
import { Schema } from "effect";
import { ReachOutcomeSchema } from "../../../../sdk/generated/code/output/schemas.ts";
import { readLocal } from "./read-local.ts";

function sample<T>(values: readonly T[], limit: number) {
  return { total: values.length, sample: values.slice(0, limit), omitted: Math.max(0, values.length - limit) };
}

export function summarize(raw: unknown) {
  const result = Schema.decodeUnknownSync(ReachOutcomeSchema)(raw);
  if (!("value" in result)) return result;
  const { value, kind, coverage } = result;
  const gaps = kind === "incomplete" ? result.coverage.gaps : [];
  const byKind = new Map<string, number>();
  for (const gap of gaps) byKind.set(gap.kind, (byKind.get(gap.kind) ?? 0) + 1);
  const direct = value.reached.filter((r) => r.depth === 1);
  return {
    kind,
    snapshot: value.snapshot,
    population: coverage.population,
    changed: value.changed.length,
    reached: value.reached.length,
    direct: direct.length,
    witnesses: sample(direct, 3).sample.map(({ via, before }) => {
      const { file, start } = "at" in via ? via.at : via.from;
      return { file, line: start.line, column: start.column, before: before ?? false };
    }),
    tests: sample(value.tests, 12),
    frameworks: sample([...new Set(value.frameworkUses?.map((item) => item.framework))], 8),
    frameworkSites: value.frameworkUses?.length ?? 0,
    leftOut: sample(value.leftOut ?? [], 3),
    gaps: { ...sample(gaps, 3), byKind: Object.fromEntries(byKind) },
    limits: value.limits,
    ...(value.closure ? { closure: value.closure } : {}),
  };
}

if (import.meta.main) {
  const [input, ...extra] = process.argv.slice(2);
  if (!input || extra.length) {
    console.error("Usage: bun reach-brief.ts reach.json");
    process.exitCode = 64;
  } else {
    try {
      const bytes = readLocal(input, 32);
      const summary = summarize(JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes)));
      console.log(JSON.stringify({ ...summary, reportSha256: createHash("sha256").update(bytes).digest("hex") }));
      if (summary.kind !== "answered") process.exitCode = 2;
    } catch {
      console.log(JSON.stringify({ kind: "invalid_report" }));
      process.exitCode = 2;
    }
  }
}
