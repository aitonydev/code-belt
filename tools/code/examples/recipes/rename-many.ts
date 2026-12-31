// Rename many symbols from a list, every rename judged before the first write.
//
//   bun rename-many.ts LIST [--project DIR] [--apply]
//
// LIST has one rename on a line, `path#Holder.name new_name`; blank lines and lines that start with
// `#` are skipped. A new name may appear once, and may not be one of the old names. Without --apply
// it lists what would change and writes nothing. An incomplete or refused answer stops it.
import { parseArgs } from "node:util";
import { Schema } from "effect";
import { codeBelt } from "../../../../sdk/generated/code/index.ts";
import { Incomplete } from "../../../../sdk/src/core/complete.ts";
import { scriptClient } from "../../../../sdk/src/transport/script.ts";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { project: { type: "string", default: "." }, apply: { type: "boolean", default: false } },
});
const [list] = positionals;
if (list === undefined) throw new Error("give the list of renames");
const client = scriptClient(codeBelt, { cwd: values.project });
const Written = Schema.Struct({ done: Schema.Struct({ recovery: Schema.Struct({ receipt: Schema.String }) }) });

const rename = (line: string) => {
  const [old = "", newName, ...rest] = line.trim().split(/\s+/);
  const [file, name] = old.split("#");
  if (file === undefined || name === undefined || newName === undefined || rest.length > 0) {
    throw new Error(`not \`path#name new_name\`: ${line}`);
  }
  return { old, target: { kind: "symbol", file, name: name.split(".") }, newName } as const;
};

// Members come first: a holder renamed first would no longer select them.
const renames = (await Bun.file(list).text())
  .split("\n")
  .filter((line) => line.trim() !== "" && !line.startsWith("#"))
  .map(rename)
  .toSorted((a, b) => b.target.name.length - a.target.name.length);

const twice = (names: ReadonlyArray<string>) => names.filter((name, at) => names.indexOf(name) !== at);
const olds = new Set(renames.map(({ target }) => target.name.at(-1)));
const news = renames.map(({ newName }) => newName);
const problems = [
  ...twice(renames.map(({ old }) => old)).map((old) => `${old} is listed twice`),
  ...twice(news).map((name) => `${name} is the new name of two symbols`),
  ...news.filter((name) => olds.has(name)).map((name) => `${name} is both an old and a new name`),
];
if (problems.length > 0) throw new Error(problems.join("\n"));

const plans = [];
for (const each of renames) {
  const answer = await client.changeRename({ target: each.target, newName: each.newName });
  if (answer.effected === "planned") plans.push({ ...each, plan: answer.plan });
}
for (const { old, target, newName, plan } of plans) {
  if (!values.apply) {
    const files = [...new Set(plan.edits.map((edit) => edit.span.file))].toSorted();
    console.log(`would rename ${old} to ${newName}: ${plan.edits.length} edits in ${files.join(", ")}`);
    continue;
  }
  try {
    const answer = await client.changeRename({ target, newName, apply: true });
    if (answer.effected === "applied") {
      console.log(`renamed ${old} to ${newName} (receipt ${answer.done.recovery.receipt})`);
    }
  } catch (error) {
    if (error instanceof Incomplete && error.written) {
      const { receipt } = Schema.decodeUnknownSync(Written)(error.partial).done.recovery;
      console.log(`changed for ${old}, not verified (receipt ${receipt})`);
    }
    throw error;
  }
}
