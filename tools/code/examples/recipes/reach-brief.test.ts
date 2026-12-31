import { expect, test } from "bun:test";
import { summarize } from "./reach-brief.ts";
const at = { file: "a.rs", start: { line: 1, column: 4 }, end: { line: 1, column: 9 } };
const value = {
  snapshot: "snap",
  changed: [],
  reached: [{ via: { at }, depth: 1 }],
  tests: ["test.rs"],
  limits: ["other_language"],
};
const full = { kind: "answered", value, coverage: { population: 2 } };
test("keeps scope, direct witnesses, and limits", () => {
  expect(summarize(full)).toMatchObject({
    kind: "answered",
    population: 2,
    snapshot: "snap",
    direct: 1,
    tests: { total: 1, sample: ["test.rs"] },
    limits: ["other_language"],
  });
});
test("a partial empty list cannot become an answer and long evidence stays explicit", () => {
  const gaps = Array.from({ length: 31 }, () => ({ kind: "no_verdict", file: "a.md", at: [], reason: "text only" }));
  const result = summarize({
    kind: "incomplete",
    value: { ...value, reached: [] },
    coverage: { population: 31, gaps },
  });
  expect(result).toMatchObject({
    kind: "incomplete",
    reached: 0,
    gaps: { total: 31, omitted: 28, byKind: { no_verdict: 31 } },
  });
});
test("do not lose failures or accept untyped input", () => {
  expect(summarize({ kind: "cancelled" })).toEqual({ kind: "cancelled" });
  expect(() => summarize({ kind: "answered" })).toThrow();
});
