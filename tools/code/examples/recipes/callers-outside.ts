// The callers of a symbol outside a folder, as JSON for the next step of a script.
//
//   bun callers-outside.ts path#Holder.name FOLDER [--project DIR]
//
// It writes nothing. An incomplete search prints no list.
import { parseArgs } from "node:util";
import { relative } from "node:path/posix";
import { codeBelt } from "../../../../sdk/generated/code/index.ts";
import { scriptClient } from "../../../../sdk/src/transport/script.ts";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { project: { type: "string", default: "." } },
});
const [symbol, folder] = positionals;
const [file, name] = symbol?.split("#") ?? [];
if (file === undefined || name === undefined || folder === undefined) {
  throw new Error("give `path#name` and a folder");
}

const found = await scriptClient(codeBelt, { cwd: values.project }).refs({
  target: { kind: "symbol", file, name: name.split(".") },
});
if (!("references" in found)) throw new Error(`${symbol} is not a symbol`);
const outside = (path: string) => relative(folder, path).startsWith("..");
const callers = found.references
  .filter((each) => (each.usage === "call" || each.usage === "construct") && outside(each.span.file))
  .map((each) => ({
    file: each.span.file,
    line: each.span.start.line,
    column: each.span.start.column,
    caller: each.holder?.name.join(".") ?? null,
    text: each.lineText,
  }));
console.log(JSON.stringify(callers, null, 2));
