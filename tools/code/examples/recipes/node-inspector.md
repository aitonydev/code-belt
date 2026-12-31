# Observe a Node breakpoint and import the capture

Use the recipe with Node 22.23.2 and a Code Belt build that supports `probe-runtime`. Run it explicitly in a fresh directory you own. The example creates and executes its fixed `score.mjs` sample. It uses an in-process Inspector session and reads only the numeric local `subtotal` at the matching pause.

From the repository root:

```sh
recipe="$PWD/tools/code/examples/recipes/node-inspector.ts"
mkdir -p "$HOME/scratch"
work="$(mktemp -d "$HOME/scratch/code-belt-node.XXXXXX")"
(
  cd "$work" &&
  node --experimental-strip-types "$recipe" prepare &&
  node --experimental-strip-types "$recipe" run --line 3 &&
  code-belt probe-runtime capture.json sample \
    --source-root /owned-sample --watch subtotal --json
)
```

The sample returns 15 after Inspector stops on line 3. The private capture contains the local value 10, the SHA-256 of the bytes reported by Inspector and the cleanup receipt. Code Belt reports a hit on line 3, caller line 7 and a recorded local. It omits the value and exits 2 because the paused reply cannot also establish the program's exit. The recipe records the process exit separately.

The recipe verifies the prepared file before execution, loads those bytes directly and verifies the source returned by Inspector. It projects the breakpoint observation into the existing retained-replies format. `/owned-sample` is the recording prefix for the synthetic location. Code Belt imports the capture offline and treats the source mapping as provisional. Compare the current file digest with `sample.recipeEvidence.sha256` before relying on a retained location.

Try line 99 in a fresh directory to see an unbound request. On the tested Node version, line 5 moves to line 7 and the recipe refuses it. Editing the prepared file before running also causes a refusal. Keep each `capture.json` private and delete it and `score.mjs` when finished.

The recipe is scoped to its generated sample, with one invocation, one pause and immediate resume. It connects a local Inspector session and reads the paused frame's local-scope property descriptors. Node recommends a separate controller for general breakpoint use. [Node Inspector breakpoint support](https://nodejs.org/download/release/v22.23.2/docs/api/inspector.html#support-of-breakpoints).

## Run the checks

Set `CODE_BELT_BIN` to the absolute path of the candidate executable. The checks create and remove their own directories under `TMPDIR`.

```sh
TMPDIR="$HOME/scratch" CODE_BELT_BIN=/absolute/path/to/code-belt \
  node --experimental-strip-types --test --test-concurrency=1 \
  tools/code/examples/recipes/check-node-inspector.ts
```
