// Delete what nothing uses under a folder, until nothing more is unused.
//
//   bun delete-unused.ts FOLDER [--project DIR] [--apply]
//
// Without --apply it lists what would go now and writes nothing. Where `unused` is incomplete, it
// takes the names that the answer settled, leaves the undecided ones, and ends with exit code 2.
// A change that ends incomplete stops it.
import { parseArgs } from "node:util";
import { Schema } from "effect";
import { codeBelt } from "../../../../sdk/generated/code/index.ts";
import { UnusedAnswerSchema } from "../../../../sdk/generated/code/output/schemas.ts";
import { Incomplete, Refused } from "../../../../sdk/src/core/complete.ts";
import { scriptClient } from "../../../../sdk/src/transport/script.ts";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { project: { type: "string", default: "." }, apply: { type: "boolean", default: false } },
});
const [folder] = positionals;
if (folder === undefined) throw new Error("give the folder");
const client = scriptClient(codeBelt, { cwd: values.project });
const Written = Schema.Struct({ done: Schema.Struct({ recovery: Schema.Struct({ receipt: Schema.String }) }) });
const kept = new Map<string, string>();
type Target = Parameters<typeof client.changeDelete>[0]["target"];
type Candidate = readonly [label: string, target: Target];

/** What `unused` settled and, when its answer is incomplete, what it did not. */
const asked = async () => {
  try {
    return { answer: await client.unused({ scope: folder }), gaps: 0 };
  } catch (error) {
    if (!(error instanceof Incomplete)) throw error;
    return { answer: Schema.decodeUnknownSync(UnusedAnswerSchema)(error.partial), gaps: error.gaps.length };
  }
};

/** Each unused file, and each unused declaration of the other files, by the name printed. */
const candidates = (answer: Awaited<ReturnType<typeof asked>>["answer"]): Array<Candidate> => {
  const files = new Set(answer.unusedFiles.map((unused) => unused.file));
  const declarations = answer.unused
    .filter((unused) => !files.has(unused.declaration.span.file))
    .map((unused): Candidate => {
      const file = unused.declaration.span.file;
      return [`${file}#${unused.name.join(".")}`, { kind: "symbol", file, name: unused.name }];
    });
  return [...declarations, ...[...files].map((file): Candidate => [file, { kind: "file", file }])];
};

/** Records a refusal as the reason why the candidate is kept, and passes on every other error. */
const keep = (label: string, error: unknown): void => {
  if (!(error instanceof Refused)) throw error;
  kept.set(label, JSON.stringify(error.refusal));
};

/** What `change delete` would delete, each judged before the first write of the round. */
const judged = async (found: ReadonlyArray<Candidate>): Promise<Array<Candidate>> => {
  const ready: Array<Candidate> = [];
  for (const [label, target] of found) {
    try {
      await client.changeDelete({ target });
      ready.push([label, target]);
    } catch (error) {
      keep(label, error);
    }
  }
  return ready;
};

const remove = async ([label, target]: Candidate): Promise<void> => {
  try {
    const answer = await client.changeDelete({ target, apply: true });
    if (answer.effected === "applied") console.log(`deleted ${label} (receipt ${answer.done.recovery.receipt})`);
  } catch (error) {
    if (error instanceof Incomplete && error.written) {
      const { receipt } = Schema.decodeUnknownSync(Written)(error.partial).done.recovery;
      console.log(`changed for ${label}, not verified (receipt ${receipt})`);
    }
    keep(label, error);
  }
};

let last: Awaited<ReturnType<typeof asked>>;
for (;;) {
  last = await asked();
  const found = candidates(last.answer);
  const ready = await judged(found.filter(([label]) => !kept.has(label)));
  if (!values.apply) {
    for (const [label] of ready) console.log(`would delete ${label}`);
    break;
  }
  if (ready.length === 0) break;
  for (const candidate of ready) await remove(candidate);
}
for (const [label, reason] of kept) console.log(`kept ${label}: ${reason}`);
if (last.gaps > 0) {
  const undecided = last.answer.undecided ?? [];
  for (const { name, declaration } of undecided) console.log(`undecided ${declaration.span.file}#${name.join(".")}`);
  console.error(`incomplete code-belt unused; gaps: ${last.gaps}, declarations left undecided: ${undecided.length}`);
  process.exitCode = 2;
}
