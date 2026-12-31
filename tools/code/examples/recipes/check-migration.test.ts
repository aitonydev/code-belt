import { expect, test } from "bun:test";
import { compare } from "./check-migration.ts";

const before = "a".repeat(64);
const after = "b".repeat(64);
const directions = ["old-old", "old-new", "new-old", "new-new", "rollback"];
const expectRows = directions.map((id) => ({ id, values: { identity: "acct-7", note: "private" } }));
const run = { before, after, observations: expectRows };
const check = (result: unknown, expected: unknown = expectRows) => compare(expected, result, before, after);

test("checks all five directions by identity independently of order", () => {
  expect(check({ ...run, observations: expectRows.toReversed() })).toMatchObject({ decision: "matched", passed: 5 });
});
test("wrong account wins over missing evidence and exposes no record values", () => {
  const result = check({ ...run, observations: [{ id: "old-new", values: { identity: "wrong", note: "private" } }] });
  expect(result).toMatchObject({
    decision: "mismatch",
    failed: [{ id: "old-new", fields: ["identity"] }],
    missing: ["old-old", "new-old", "new-new", "rollback"],
  });
  expect(JSON.stringify(result)).not.toMatch(/wrong|private|acct-7/);
});
test("stale, missing, unexpected and duplicate observations never pass", () => {
  expect(check({ ...run, after: before }).decision).toBe("unknown");
  expect(check({ ...run, observations: expectRows.slice(1) }).decision).toBe("unknown");
  expect(check({ ...run, observations: [...expectRows, expectRows[0]] }).decision).toBe("unknown");
  expect(check({ ...run, observations: [...expectRows, { id: "other", values: { a: "b" } }] }).decision).toBe(
    "unknown",
  );
});
test("a duplicate cannot hide a contradiction", () => {
  const extra = { id: "rollback", values: { identity: "acct-7", note: "changed" } };
  expect(check({ ...run, observations: [extra, ...expectRows] }).decision).toBe("mismatch");
});
test("rejects vacuous or malformed keys and treats missing fields as evidence of a changed shape", () => {
  for (const malformed of [
    [],
    [...expectRows, expectRows[0]],
    [{ id: "a", values: {} }],
    [{ id: "a", values: { x: 2 } }],
  ])
    expect(() => check(run, malformed)).toThrow();
  expect(check({ ...run, observations: [{ id: "rollback", values: { identity: "acct-7" } }] })).toMatchObject({
    decision: "mismatch",
    failed: [{ id: "rollback", fields: ["note"] }],
  });
});
