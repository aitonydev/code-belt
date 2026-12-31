# Code Belt

[![Release](https://img.shields.io/github/v/release/aitonydev/code-belt)](https://github.com/aitonydev/code-belt/releases)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)
![Platform: Linux x86-64](https://img.shields.io/badge/platform-Linux%20x86--64-lightgrey)

**Check what a change will touch. Apply it with a way back.**

Code Belt tells you and your coding agent what refers to a symbol, what stands in the way of deleting it, and what a rename would edit. It asks established language servers, names the one behind each answer, and says when it knows that it could not look somewhere.

It is one executable: a command line and a Model Context Protocol (MCP) server over standard input and output. It runs on your machine and calls no model.

**Use a trusted checkout.** Even a read can start language servers, project plugins or build scripts. Inspect unfamiliar projects in an isolated environment without credentials. Keep source and receipts private. See [security and recovery](SECURITY.md).

## Set it up with your agent

Copy this into Claude Code, Codex or another coding agent, started in your project's folder. GitHub shows a copy button at the top right of the box.

```text
Install Code Belt 0.3.0 for my user and set it up in this project. Do not use sudo. Change nothing except ~/.local, this project's AGENTS.md and CLAUDE.md, and your own MCP settings; caches in ~/.cache, ~/.npm, ~/go and /tmp are fine, and so is ~/.rustup for `rustup component add`. If a step fails, show me the error and do not work around it.

1. Check the machine. `uname -sm` must say "Linux x86_64" and `ldd --version` must show glibc 2.35 or later, not musl. Below 2.39 every command prints a loader warning about GLIBC_2.39, which is harmless. On any other machine stop and tell me there is no build for it.
2. Download code-belt-0.3.0-linux-x86_64.tar.gz and SHA256SUMS from https://github.com/aitonydev/code-belt/releases/download/v0.3.0/ into a new temporary folder. Run `sha256sum -c SHA256SUMS` there and stop unless it says OK.
3. Extract the archive into ~/.local/share/code-belt/ and link its `code-belt` and `code-belt-setup` into ~/.local/bin/. Code Belt finds language servers through PATH. If ~/.local/bin is not on mine, put `export PATH="$HOME/.local/bin:$PATH"` before every command below, give me that line for my shell profile, and tell me to open a new terminal and restart you there before you use the MCP server.
4. In the project's root run `code-belt setup`. It lists the languages it found and an install command for each missing language server. Install those for my user only: for TypeScript and JavaScript run `npm install -g --prefix ~/.local tsrs@7.1.0`, for Go run `GOBIN=$HOME/.local/bin go install golang.org/x/tools/gopls@v0.25.0`, for Python run `code-belt-setup python`. Skip Ruby and Java servers and tell me what they need. If the project uses JavaScript or TypeScript, also run `code-belt-setup fallow`, which Code Belt needs before it can say that nothing uses a declaration. If one needs a toolchain that is not on this machine, skip that language and tell me.
5. Check that the project's own dependencies are installed. If they are not, ask me before you install them.
6. Run `code-belt setup --apply`. It adds a short marked section to AGENTS.md. Claude Code reads CLAUDE.md instead, so if you are Claude Code make sure CLAUDE.md contains the line @AGENTS.md and keep everything else in it.
7. Connect yourself, with the full path: `claude mcp add code-belt -- /full/path/to/code-belt serve` or `codex mcp add code-belt -- /full/path/to/code-belt serve`. For another client add the same command to its MCP settings. This server only reads. Do not add --allow-changes unless I ask for it.
8. Prove that it works. Pick a function that several files of this project use, run `code-belt refs path/to/file#functionName`, and compare the answer with a text search. Exit code 2 is not a failure: the answer is real and names what it could not check.
9. Tell me in a few lines what you installed and where, which languages work and which do not, what step 8 found, and how to remove it, from the "Remove it" section of the README.md in the archive. Do not commit anything.
```

To do it by hand, see [Install](#install) and [Connect an agent](#connect-an-agent).

## A first question

This is [spf13/cobra at 27be414](https://github.com/spf13/cobra/tree/27be41434d8149d6d08273b751ec070ad9bf6479), with [gopls](https://pkg.go.dev/golang.org/x/tools/gopls) 0.25.0 on `PATH`. Can `findSuggestions` be deleted?

```console
$ code-belt can-delete command.go#Command.findSuggestions
no: 2 references to Command.findSuggestions
answered: 2 references · 1 other occurrence · 3 occurrences, all examined
scope: workspace /home/you/cobra · symbol command.go#Command.findSuggestions
references in product files: 2 in 1 file
  args.go
    in legacyArgs, lines 28–39
      36:84  call  return fmt.Errorf("unknown command %q for %q%s", args[0], cmd.CommandPath(), cmd.findSuggestions(args[0]))
    in OnlyValidArgs, lines 51–66
      61:81  call  return fmt.Errorf("invalid argument %q for %q%s", v, cmd.CommandPath(), cmd.findSuggestions(args[0]))
no reference in test, generated, tooling files
other occurrences:
  command.go
    781:19  [declaration]  func (c *Command) findSuggestions(arg string) string {
limits: computed property names · names built from strings · consumers outside this workspace · other languages · files ignored by Git that the provider does not name
provider: gopls 0.25.0
next: code-belt show command.go#Command.findSuggestions --line 781  (the full source of the selected declarations is not included in this answer)
```

The first line is the verdict. `limits` is what no answer of this kind can see. A library's users are outside the workspace, so "no reference here" never means "no user anywhere".

A change is a plan until you add `--apply`. Before you do, close other programs that are writing the same files, or use a separate worktree: [a save through a file that is already open can be lost](SECURITY.md#what-to-assume).

```console
$ code-belt change rename cobra.go#ld levenshtein
planned: 4 edits; nothing was written, and --apply applies it
each edit writes levenshtein, at line:column of the old name
  cobra.go  191:4, 192:6
  cobra_test.go  111:11
  command.go  867:27
still spelled outside its code, not edited; read each line:
  cobra_test.go  115
provider: gopls 0.25.0
```

## What can you build with Code Belt?

Start with [a saved rename plan](docs/review-a-change.md). In a copy of VS Code, the plan had 13,635 edits in 1,143 files. Our review screen groups those edits and lets us go straight to a particular file and line. It keeps the 77 lines that still mention the old name separate. One was in a comment.

We use this in the Observatory, our internal engineering tool. You can build your own view with the [JSON example](docs/review-a-change.md). A reviewer can see where the same workaround keeps spreading. An agent can follow the callers, fix the common cause and run tests. A separate tool, Gates, can block a change that fails a configured check.

[See how we review an agent’s work](https://aitony.dev/observatory)

## How it compares

We asked five tools the same question about 173 functions, types and methods in 20 open-source projects: *where is this used?* Code Belt ran as a development build from December 2026. We did not repeat the test on the release archive. Each answer is a set of lines. We compared it with a key made by the language's own compiler or checker, and by reading where a checker cannot see a use. No tool in the test made a key.

| Tool | Every line, and no wrong one | Missed lines, and warned | Missed lines, no warning | Every line, plus wrong ones |
| --- | ---: | ---: | ---: | ---: |
| **Code Belt**, `1b0b8325f` | **150** | 21 | **0** | 2 |
| Serena 2.1.0 | 125 | 4 | 44 | 0 |
| CodeGraph 1.6.7 | 104 | 0 | 67 | 2 |
| Gortex 0.64.16 | 101 | 32 | 31 | 9 |
| ripgrep 16.0.0, whole word | 83 | 0 | 2 | 88 |

**We wrote this comparison, and we repaired Code Belt after the first 120 questions.** So we drew 53 more on six other projects, with the build frozen. The lead is smaller there, and that is the fairer figure:

| Every line, and no wrong one | First round, 120 | Second round, 53 |
| --- | ---: | ---: |
| Code Belt | 111 | 39 |
| Serena | 92 | 33 |
| CodeGraph | 75 | 29 |
| Gortex | 71 | 30 |
| ripgrep | 52 | 31 |

**What changed after the comparison?** We narrowed a warning about missing packages and reran Code Belt on all 173 questions. The table above is the frozen comparison. The rerun used the same questions after we had seen the answers.

In the frozen run all 78 answers without a warning were exact. In the rerun, on a development build with changes that were not committed yet, **112 of 113** were exact. The exception was `StringSchema.notRequired` in yup. The result included five calls to related methods. Review overrides before using the list to edit code.

Warnings on exact answers fell from 72 to 37. The rerun had 149 exact answers, 20 partial answers with warnings, two refusals and two answers with extra lines. One previously exact Rust query lost its connection to the background process. Neither run silently omitted a required line in this sample. A warning can still leave you with many places to inspect.

<details>
<summary>How it was measured, and where Code Belt did badly</summary>

- **What counts as a warning** is anything in the reply that says it may be short: `incomplete` from Code Belt, a caveat or a suppressed match from Gortex, a list that was cut, a refusal, an error.
- **None of the seven Rust answers of the second round is complete.** [mio](https://github.com/tokio-rs/mio) holds code for Windows, the BSDs and WASI, and rust-analyzer reads one platform at a time. The answers named 300 of the 302 lines they missed, 277 of them for one type. [You can choose the platform](#what-it-cannot-do).
- **Two answers list calls that belong to a related method.** In [yup](https://github.com/jquense/yup), a method overrides one of its base class, and TypeScript's server returns the calls of the whole family. Code Belt passed on 45 lines too many.
- CodeGraph was asked for the callers of the declaration. That lists calls and some other uses, and does not claim to list all.
- ripgrep searched for the whole word in the files of the project's language. It misses only what is not spelled there.
- 24 of the 173 declarations have no use, so the right answer is an empty list. Another 27 were drawn and left out, because no checker or reading could settle their key.
- Lines that a tool may list or not, such as a link in a comment, are ignored. Two uses on one line count once.
- Speed is not compared, because the machine was shared.
- The answers of Serena and CodeGraph in the first round are from 26 December 2026, the others from 30 December, all with the releases in the table. Java ran with JDT LS 1.65.0-SNAPSHOT and Ruby with ruby-lsp 0.26.11.
- Projects of the second round: yup, mocha, mio, arrow, logrus and Commons Pool. Of the first: ts-pattern, h3, pino, validator.js, attrs, Werkzeug, cli, pflag, textwrap, serde_json, Commons CLI, JavaPoet, Faraday and factory_bot.

</details>

## One rename, 13,635 edits, one recovery receipt

“Could you review a quick rename?” Git reports **1,143 files, 13,299 additions and 13,299 deletions** for the patch below. [GitHub displays at most 300 files in one diff](https://docs.github.com/en/repositories/creating-and-managing-repositories/repository-limits#diff-limits). How would you spot one wrong edit on file 844?

We had good rename tools long before coding agents. What I want in the review is evidence of what the agent selected, what it left alone and what happens if my work overlaps. Two identical-looking calls illustrate why. In [the editor settings](https://github.com/microsoft/vscode/blob/19e0f9e681ecb8e5c09d8784acaa601316ca4571/src/vs/editor/common/config/editorOptions.ts#L1385), `nls.localize` is live code. In [an old task template](https://github.com/microsoft/vscode/blob/19e0f9e681ecb8e5c09d8784acaa601316ca4571/src/vs/workbench/contrib/tasks/common/taskTemplates.ts#L147-L219), it sits inside a block comment. Both would compile after a text replacement.

On a disposable copy of [VS Code 1.100.0](https://github.com/microsoft/vscode/tree/19e0f9e681ecb8e5c09d8784acaa601316ca4571/src), we renamed the overloaded `localize` function. We checked every byte under `src`, including files the tool left alone.

| Question | What we observed |
| --- | --- |
| Which sites should change? | VS Code's pinned TypeScript checker resolved 13,635 identifiers to the declaration. We froze those offsets before the edit. |
| Which sites changed? | All 13,635 across 1,143 files. No extra edits. A whole-word search of the TypeScript files also matched 46 other places. |
| What if someone saves another change? | We saved a comment in one edited file. Recovery refused and preserved all 5,395 files, including the comment. |
| Could we undo the rename? | After removing only our comment, recovery restored every original file hash. |

The independent key and byte comparison were part of the experiment. Code Belt itself supplies the plan, check result and recovery receipt. We reconstructed the diff from the verified output with Git’s default three context lines. It was never submitted to Microsoft.

The underlying language server, tsrs, returned the same edit set directly and faster. Code Belt adds a reviewable plan, checks for changes to the inputs, runs the project checker and records how to recover. Use the server directly when all you need is its edit list.

<details>
<summary>Reproduce the trial and see its limits</summary>

Use an isolated Linux checkout without credentials. Install locked dependencies with `npm ci --ignore-scripts` at the pinned root. Put tsrs 7.1.0 on PATH; it reports TypeScript 7.1.2. Start with a clean tree and use a private working directory for the plan. Run from `src`.

```sh
trial=$(mktemp -d)
code-belt change rename 'vs/nls.ts#localize' translateForTrial \
  --line 81 --sessions call --json > "$trial/preview.json"
jq -e '.kind == "answered" and (.value.plan.edits | length == 13635)' "$trial/preview.json"
jq '.value.plan.edits[:3]' "$trial/preview.json"
```

Review the preview. Only in the disposable copy, apply that plan and read the result before recovering.

```sh
jq -c '{plan: .value.plan}' "$trial/preview.json" |
  code-belt change apply --request - --json > "$trial/result.json"
jq '{kind, coverage, receipt: .value.recovery.receipt}' "$trial/result.json"
git diff --stat -- . | tail
```

After inspecting the diff, use `code-belt change recover RECEIPT` and check `git status --short -- .`. Keep any work made since the edit. Never discard someone else's save to make recovery succeed.

**Verify every file without the benchmark suite.** From the repository root on Linux, run the following before editing, after applying and after recovery. Start each trial from the original tree. Use the pinned source with LF line endings and no generated files under `src`.

```sh
find src -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum
```

| Tree | SHA-256 of the sorted file manifest |
| --- | --- |
| Original or recovered | `5ca961ab73ee0bcbf3a8fbc6a546ca77fe75ab0ba66de3acb18d80e00de48243` |
| After the localize rename | `55a8df80fcb8acb60ffa346a44a9a926601926a2a88a61f4dad6ffb7f53517bf` |
| After the separate URI rename including five links | `e557e789d589253abedb1fb5b2bb90f071fd4e5673e2f8d67fe8d0999fd01ad5` |

A different hash deserves a diff. It can also mean a different source checkout, a provider change or a different decision about an alias.

**Independent check.** Using TypeScript 5.9.0-dev.20250416 and the project's `src/tsconfig.json`, we walked the compiler's source trees and compared identifier symbols to the declaration after resolving aliases. We used no rename API for the key. We replaced exactly those byte ranges in memory and compared SHA-256 digests and the full path set. The language server's own check had existing errors and reported no new ones. A separate `tsc --noEmit` check, which we prepared ourselves, passed on both trees after we provided the missing `@tensorflow/tfjs-backend-cpu@3.21.0`, shared the locked WebGPU types and added `long` to the configured ambient types. We did not change project source to make it compile.

**Scope.** An author-selected stress test on a shared Linux machine, first run on 27 December 2026 and repeated on 30 December with development revision `1b0b8325f`. Both runs left the same tree, byte for byte. In the second, the preview took 5.9 seconds. Applying the saved plan, with its built-in check, took 25.3 seconds and peaked at 1.97 GB. Recovery took 8.5 seconds. Each time is one run. This covers the selected source project. Extensions, downstream consumers, the localisation pipeline and running the editor were outside the test.

</details>

### What a simpler tool can do

For the same two symbols, we counted sites against the frozen key. Each cell shows **missed / extra**. Smaller is better. The first three rows measure search hits. The last two measure the code locations targeted by a rename. Only Code Belt was asked to write and recover these files.

| Method | `localize` · 13,635 | `URI` · 12,112 |
| --- | ---: | ---: |
| Whole word in TypeScript files | 0 / 46 | 0 / 631 |
| ast-grep · identifiers and type identifiers | 4,417 / 0 | 0 / 0 |
| ast-grep · also properties and shorthands | 0 / 0 | 0 / 4 |
| Direct tsrs | 0 / 0 | 0 / 5 documentation links |
| Code Belt | 0 / 0 | 0 / 5 documentation links |

The wider ast-grep rule was added after the first run. Each rule was exact on one symbol. Code Belt used the same rename operation on both. An early build timed out twice on `URI`, and we changed how it feeds documents to the server. On 30 December the preview took 51 seconds, the write with its check 71 seconds and recovery 20 seconds. The result includes five edits in JSDoc links, which are outside the code key.

**One consequential difference.** Direct tsrs returned `ResourceUriTrial as URI` at a re-export. Code Belt changed the export to `ResourceUriTrial`. Both target the same site. If you want a stable public name, retain an alias and check downstream callers separately. Counting only identical replacements would give direct tsrs 12,111 of 12,112 plus six differences.

<details>
<summary>Repeat the location comparison</summary>

Run each tool against an unchanged tree. For `URI`, use `vs/base/common/uri.ts#URI`, line 98, and the new name `ResourceUriTrial`. Code Belt wrote 12,117 edits in 1,394 files, passed the separate project type check and restored all 5,395 original hashes.

The text control matches the case-sensitive name in `.ts` files with no adjacent ASCII word character or dollar sign. For ast-grep 0.51.4, scan TypeScript for `^localize$` or `^URI$` in `identifier` and `type_identifier` nodes. For the broader rule also include `property_identifier`, `shorthand_property_identifier` and `shorthand_property_identifier_pattern`. Compare file and starting byte offset, retaining duplicate matches. For direct tsrs, initialise one fresh LSP session at the source root, open only the declaration file and send `textDocument/rename` at the declaration. Convert UTF-16 locations to source byte offsets. Compare replacement text as well as locations.

The two names were chosen for scale. This comparison measures these queries and rules only. The direct server, a syntax scan and an applied change have different costs. Code Belt uses tsrs itself. There is no independent language-engine or general speed win here.

</details>

## How it works

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/how-dark.svg">
  <img alt="A question goes to the project's language server, a syntax tree and the conventions of its frameworks. The answer opens with a verdict: answered, incomplete with each place it could not settle, or refused with the reason. A change is planned, applied, checked and can be recovered." src="docs/how-light.svg">
</picture>

A fourth verdict, `unavailable`, names a program that the question needs and how to get it. Every verdict has its own [exit code](#reading-an-answer).

## What has been tested

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/matrix-dark.svg">
  <img alt="Matrix cases passing by operation and language on real repositories. The counts and the sample are written in the figure." src="docs/matrix-light.svg">
</picture>

Each cell counts cases on pinned open-source repositories in which Code Belt was expected to do or answer something, judged by that project's own checks or by a key made without Code Belt. **A grey "declines" cell means the matrix has no case there in which Code Belt does the job.** The figure states its own sample and builds. A green cell says those cases passed, not that your project will. [Check a result](#check-a-result).

On 30 December 2026 we collected 1,532 results for 1,571 cases across 43 projects. Code Belt completed 1,239 jobs, correctly declined 172, declined 56 possible jobs and did not support 65. The 39 Mac cases were not run. The figure combines 1,219 observations from one development build and 313 from the next. Neither build alone ran the entire matrix, and we did not run it again on the release archive. No latest result was graded wrong, but five PetClinic changes failed a concurrency test on the first pass and passed on the repeat. We have not isolated why.

On the Linux preview, the Rust import shared by two Cargo targets passed both project checks and recovery. Two jobs still stopped short. The Writebook rewrite wrote nothing, because it could not parse one helper, and a Kener folder move stopped at a route expression. Moving a folder when the same expression occurred only in a comment passed and recovered.

Four JavaScript selections exposed a difference between providers. With tsrs alone the first preview returned import actions but missed the requested extraction. Adding the pinned TypeScript 6 bundle exposed that action on all four selections. We score the default setup separately.

## Install

The preview binary targets Linux x86-64. Apple silicon needs a separate build and installation check. There is no Windows binary.

### A release binary

Download the archive for your platform and `SHA256SUMS` from the [releases](https://github.com/aitonydev/code-belt/releases), then:

```sh
# From the directory containing both downloads
grep 'linux-x86_64.tar.gz$' SHA256SUMS | sha256sum -c -
tar -xzf code-belt-0.3.0-linux-x86_64.tar.gz
export PATH="$PWD/code-belt-0.3.0-linux-x86_64:$PATH"
code-belt --version
printf 'export function square(n: number) { return n * n }\n' | code-belt show --stdin --language typescript
```

The Linux binary is built for glibc 2.39. On Ubuntu 22.04, with glibc 2.35, our install test also passed, and each command printed a harmless loader warning about `GLIBC_2.39`. It does not run on Alpine or another musl system. A checksum shows that the file is the one the release lists; it does not prove who published it.

### From source

You need Git, a C toolchain and [rustup](https://rustup.rs). The repository pins Rust 1.100.0 and rustup installs it.

```sh
git clone --branch v0.3.0 https://github.com/aitonydev/code-belt
cd code-belt
cargo build --release --locked -p code-belt --bin code-belt
./target/release/code-belt --version
```

### Remove it

These are the places that the setup above uses. Run `code-belt session stop` in each project first. The background process that keeps language servers ready ends by itself after ten idle minutes.

```sh
claude mcp remove code-belt        # in each project where you added it; for Codex once: codex mcp remove code-belt
rm -f ~/.local/bin/code-belt ~/.local/bin/code-belt-setup
rm -rf ~/.local/share/code-belt    # the program
rm -rf ~/.local/share/ait-tools    # what code-belt-setup installed: the Python server, its Node, Fallow
rm -rf ~/.cache/code-belt
rm -rf ~/.local/state/code-belt    # the receipts: without them an earlier change can no longer be recovered
```

In each project delete the section of `AGENTS.md` between the two `code-belt` marks, and the line `@AGENTS.md` in `CLAUDE.md` if the setup added it and you do not want it. Language servers that you installed yourself, such as tsrs or gopls, stay until you remove them with the tool that installed them.

## Supported languages and frameworks

Questions about meaning need the language's own server, which you install. `code-belt describe`, run in your project, says what it found and how to get what is missing. `match`, a snippet on standard input, and `show` of source code need nothing else. `show` of a JSON or YAML file needs its server.

| Language | Questions | Rename | Move | Delete | What to know |
|---|---|---|---|---|---|
| TypeScript, JavaScript | yes | yes | yes | yes | Install the project's dependencies first. A value typed `any` leaves a named gap |
| Rust | yes | yes | yes | yes | The first question waits for rust-analyzer. Check documentation examples separately |
| Go | yes | yes | yes | yes | One build configuration at a time: a file that its `//go:build` line leaves out is refused, with the setting that includes it |
| Python | yes | yes | yes | yes | Untyped values, and names in strings, leave named gaps more often than elsewhere |
| Java | yes | yes | yes | yes | Maven and Gradle projects. Needs Java 25 to run the server |
| Ruby | yes | no | no | rarely | Limited. No check of Ruby source would show a call that a change missed |
| SQL, CSS, HTML, JSON, YAML, Markdown, shell | syntax | no | no | no | Outline, structural search and rewrite, exact replacement |

"Yes" means that it does this on real projects in [the matrix](#what-has-been-tested), and still declines cases there that it cannot settle.

| Server | Install | Tested version |
|---|---|---|
| tsrs (TypeScript, JavaScript) | `npm install -g tsrs@7.1.0` | 7.1.0, which reports the TypeScript version, 7.1.2 |
| rust-analyzer | `rustup component add rust-analyzer rust-src` | 1.100.0, 0.3.3170 |
| gopls | `go install golang.org/x/tools/gopls@v0.25.0`, then put the folder that `go env GOPATH` names, plus `/bin`, on `PATH` | 0.25.0 |
| basedpyright | `code-belt-setup python` | 1.40.3 |
| Eclipse JDT LS (`jdtls`) | put JDT LS on `PATH` and set `JAVA_HOME` to JDK 25 for the tested snapshot | not reported by the server |
| ruby-lsp | `gem install ruby-lsp` | 0.27.0.beta5 |
| Fallow, not a server: needed to say that nothing uses a JavaScript or TypeScript declaration | `code-belt-setup fallow` | 4.1.0 |

One command installs the Python server. It downloads the pinned release and the Node runtime that runs it, checks both digests, and puts them where Code Belt looks. Nothing else needs to be set.

```sh
code-belt-setup python
code-belt describe
```

In a source checkout the same command is `cargo run --locked -p ait-release --example code-belt-setup -- python`. If you already have a copy of that release, name its package folder in `CODE_BELT_BASEDPYRIGHT_DIR`.

`code-belt-setup` installs named programs. The separate `code-belt setup` command inspects the project and can write guidance. Detecting a server does not guarantee a complete answer.

Frameworks call code that nothing in the source refers to. Code Belt knows these conventions, and treats an annotation or decorator that it does not know as a possible use:

| Framework | What Code Belt knows | What it does not |
|---|---|---|
| Next.js, Expo, Convex and others that [Fallow](https://github.com/fallow-rs/fallow) recognises | Files that the framework reaches, such as a route or a page | Needs `code-belt-setup fallow` and the project's packages installed. Without them an answer about such a project is incomplete, and "nothing uses this" is never complete in any JavaScript or TypeScript project |
| NestJS | Its providers, controllers, routes and validated fields | |
| Angular | Component templates, when a class member is renamed ([optional bundle](tools/code/config/README.md)) | References and deletion do not read templates |
| Vue, Astro | Their files, when a TypeScript declaration is renamed or a file moves ([optional bundle](tools/code/config/README.md)) | References and deletion name each unread file as a gap |
| Svelte | Definitions in the script of a component ([optional bundle](tools/code/config/README.md)) | Templates |
| Django | Template tag libraries, app labels and settings that name code in strings | Names that code puts together while it runs |
| Rails | Controllers, helpers, channels and mailboxes count as reached | Changes to Ruby code, as above |
| Spring, JPA | Annotated declarations, declared queries, persisted fields, and names in XML files as possible uses | |

There is no special rule for a Rust or Go web framework, because the compiler sees the routes. The matrix has projects that use Axum, Tauri, Leptos, Bevy, GPUI, Chi, Gin and Echo.

**Generated code.** Build the project first: code that does not exist yet cannot be seen. What the build has written counts, also when Git ignores it:

| Language | What is read |
|---|---|
| TypeScript, JavaScript, Go | Generated files that the project's own configuration includes, as ordinary references |
| Rust | Generated modules as ordinary references, and what `build.rs` writes, as a named gap |
| Python | Ignored files that the project imports, as ordinary references |
| Java | Generated sources that the build declares, as ordinary references; the usual output folders of Maven and Gradle otherwise, as a named gap |
| Ruby | Files in the project. Tested on one sample only |

A named gap gives the file and line and keeps the answer incomplete, so nothing is deleted because of it.

A language server and a project's build can run code from the project. Read [SECURITY.md](SECURITY.md) before you point Code Belt at a repository you do not trust.

### Java server startup

If `jdtls` responds with a malformed header, read the Eclipse configuration log before retrying. Compare its `java.version` with the runtime required by that JDT LS build. The launcher may run through `#!/usr/bin/env python3`. A version manager can change `JAVA_HOME` when it starts Python. Check the environment **inside the project** with `python3 -c 'import os, sys; print(sys.executable, os.environ.get("JAVA_HOME"))'`. Keep the project’s build JDK independent of that choice.

### Extracting JavaScript and TypeScript expressions

A selection can have import actions even when the server cannot extract a constant. For example, in a file containing `export const value = 2 + 3;`, select the expression with `code-belt change list src/main.ts:1:22-1:26`. Columns start at one and the final column is included.

With tsrs alone, a selection spanning several characters returns the available actions and an `incomplete` verdict. To include extraction actions, prepare the [pinned TypeScript 6 bundle](tools/code/config/README.md), install the Node runtime and set the bundle directory in the process that runs Code Belt. For a binary installation the commands are

```sh
code-belt-setup code-node
export CODE_BELT_COMPONENTS_DIR=/absolute/path/to/the/prepared/bundle
code-belt describe
```

Repeat the list command and use the action name returned for that exact selection. Configure the same variable in your MCP host. The bundle is optional and Code Belt never fetches it during a question.

## Connect an agent

Start the agent in your project's folder.

```sh
claude mcp add code-belt -- /absolute/path/to/code-belt serve        # Claude Code; add --scope user for every project
codex mcp add code-belt -- /absolute/path/to/code-belt serve         # Codex
```

Any other MCP client takes the same command:

```json
{ "mcpServers": { "code-belt": { "command": "/absolute/path/to/code-belt", "args": ["serve"] } } }
```

Then tell the agent when to use it. `code-belt setup` lists the languages of the project, which of their servers are ready and how to get the rest, and shows a short text for `AGENTS.md`. It writes nothing until you ask:

```sh
code-belt setup            # look
code-belt setup --apply    # write the text between two marks in AGENTS.md; run it again after an upgrade
```

By default the server offers one tool, `code-belt`, whose `args` are the words of one command, and it offers only commands that read. `serve --operations` adds one typed tool for each read operation. `serve --allow-changes` also offers the commands that edit files. Use it only in a checkout you are willing to have edited.

## Commands

| Question | Command |
|---|---|
| Where is this name declared? | `code-belt find Name` |
| What refers to it? | `code-belt refs path#Name` |
| Can they be deleted? | `code-belt can-delete path#Name path#Other` |
| What does it use? | `code-belt uses path#Name` |
| What is in this file or symbol? | `code-belt show path` or `code-belt show path#Name` |
| What in this folder has no reference? | `code-belt unused folder` |
| What can this change reach, and which tests? | `code-belt reach --staged` |
| Where does this syntax occur? | `code-belt match --language rust --pattern '$X.unwrap()'` |
| Rename, move or delete | `code-belt change rename`, `code-belt change move`, `code-belt change delete` |
| What does this project need, and what should its agents read? | `code-belt setup` |
| Undo an applied change | `code-belt change recover <receipt>` |

`path` is the file that declares the name. Write a method as `Type.method`, and add `--line N` when a name is declared twice. `code-belt help` lists every command.

## Reading an answer

With `--json`, check `kind` before anything else.

| Exit | Meaning |
|---|---|
| 0 | Answered |
| 1 | Answered, and the answer is not the one expected, for example `can-delete` says no |
| 2 | **Incomplete**: what is listed is real, and the gaps are named. It is never "nothing" |
| 3 | Refused, with the reason |
| 4 | Something it needs is missing, with the command that gets it |
| 64, 70, 130 | Malformed command, output not written, cancelled |

## Where did the call go?

Suppose `score` has a caller that imports it under a different name.

```rust
pub fn score(n: i32) -> i32 { n + 1 }
use crate::score as rate;
pub fn bill() -> i32 { rate(4) }
```

Save this as `src/lib.rs` in a Rust library. Run these from its root with rust-analyzer available.

```sh
code-belt refs 'src/lib.rs#score' --usage call
code-belt uses 'src/lib.rs#bill' --usage call
code-belt change rename 'src/lib.rs#score' points
```

The incoming and outgoing questions should agree about the call on line 3. The preview should change the declaration and the import target. The local spelling `rate` stays. When reviewing a large change, count affected callers separately from proposed edits. The [caller check](tools/code/examples/recipes/check_callers.py) compares the two directions on the same snapshot. Agreement covers only the bodies you asked it to inspect. The check compares source fingerprints. A different fingerprint can mean a file changed or that the provider read additional inputs, such as ignored generated files. In either case the check leaves the comparison open.

## Read a saved debugger observation

Try the [Node Inspector walkthrough](tools/code/examples/recipes/node-inspector.md) on the fixed sample. It stops on the third line, reads a number and saves a recording locally. Then ask for a breakpoint on line 99. The result changes from a hit to an unbound breakpoint. Neither run can tell you what happens on an input you did not try.

```sh
code-belt probe-runtime capture.json after --against-run before \
  --source-root /captured --watch selected --json
```

Use a private recording inside the workspace. The file is a JSON object keyed by run name. Each entry contains the retained mcp-debugger `start_debugging` reply and any corresponding `set_breakpoint`, `list_breakpoints` and `get_local_variables` replies. See the [paired example](tools/code/tests/process/runtime.rs). The reader opens the recording without starting the debugger.

A breakpoint can show zero hits because a line went unvisited or because the debugger never bound it. Check the binding and run outcome before acting on that number. A source prefix maps recorded paths provisionally. Check the original build separately against the source you intend to edit. The capture does not establish that link. A display comparison needs a uniquely named structured local and the corresponding unclipped stop snapshot. A difference in two debugger displays is evidence about that pair of stops. Coverage can still be incomplete.

## From a script

**Check before retrying.** A verification failure can leave edits on disk. Inspect the diff, the reported files and the receipt. Preserve concurrent changes. Use `code-belt change recover <receipt>` only when you intend to undo that change.

To find places and then change them, import a client instead of reading the command's text. A call returns the complete answer. An incomplete or refused one raises, so a script that checks nothing stops instead of going on with half a list.

```python
import sys

sys.path.insert(0, "<code-belt>/sdk/generated/code")
from code_belt import CodeBelt, SelectorSymbol

belt = CodeBelt(cwd="path/to/project")
target = SelectorSymbol(file="src/mail.py", name=["send"])
print(len(belt.refs(target=target).references), "references")
print(belt.change_rename(target=target, new_name="deliver", apply=False))
```

`<code-belt>` is a checkout of this repository, and `code-belt` must be on `PATH`. Python needs no package; it has `refs`, `uses`, `unused`, `change rename` and `change delete`. TypeScript has every operation, and needs [Bun](https://bun.sh) and one `bun install` in the checkout.

Four whole scripts are in [tools/code/examples/recipes](tools/code/examples/recipes), each in both languages. Copy one and change it.

| Recipe | What it does |
|---|---|
| `delete_unused FOLDER` | Lists what nothing in this workspace uses, round by round, and what it had to keep and why |
| `rename_many LIST` | Judges every rename of a list before it writes the first |
| `callers_outside path#name FOLDER` | Prints the calls of a symbol from outside a folder, as JSON |
| `check_callers path#name path#caller` | Compares incoming calls with calls made by the named body on the same snapshot and prints the first missing position |

The first two write only with `--apply`. Read the preview first: a library's export that only other projects use counts as unused here.

## What it cannot do

- **It cannot prove that code is unused.** Reflection, names built from strings, computed properties and users outside the workspace are out of its sight. It lists these as limits or gaps.
- **Rust documentation can contain real callers.** Code Belt checks identifiers in unlabelled and Rust-labelled example fences in doc comments. A candidate without a definition keeps a gap. It cannot establish every example’s binding. Run `cargo test --doc` before relying on an API change. This matters even when ordinary unit tests pass.
- **Very large Rust workspaces need much memory and time.** rust-analyzer must load the whole workspace before Code Belt can move or rename. For Zed it used more than 10 GB, and on our busy 40 GB test machine the system stopped it or it did not finish. Code Belt waits up to 15 minutes; when the server ends or runs out of time, Code Belt refuses and writes nothing. After an edit, Code Belt runs `cargo check` on the changed packages and every package that depends on them, so a change to a widely used crate takes longer to check.
- **It does not run your program.** After `--apply`, Code Belt runs the compiler or type checker where the language has one, says whether the change added an error, and keeps a receipt to undo it. That is not a passing test. Run your tests after a change.
- **Support is uneven across languages.** The figure shows where it declines. It does not rename or move Ruby code, because no check of Ruby source would show a call that the change missed.
- **It cannot type every value.** JavaScript, TypeScript and Python may leave the type of a value open. When a member's name also stands on such a value, the rename names those places and writes nothing. Read them, then add `--accept-gaps` to go ahead. The outcome still lists them and exits 2.
- **One Rust question reads at most four nested Cargo workspaces.** `refs`, `can-delete` and `reach` also ask about uses in a nested workspace, such as `fuzz` or an example with its own `Cargo.toml`. Each needs its own rust-analyzer, so the first such question takes longer. Uses in a fifth, or in one that Cargo cannot load, stay named gaps.
- **Rust answers cover one platform at a time.** Code behind another platform's `#[cfg]` is named as a gap. To ask about it, set the target in the project's `.cargo/config.toml`, for example `[build]` with `target = "x86_64-pc-windows-gnu"`, and ask again.
- **In JavaScript and TypeScript, `refs` on a method that overrides another lists the calls of the whole family.** The answer shows the related declarations, but not which of them each call reaches.
- **`reach` follows imports and references, not behaviour.** Do not use an incomplete `reach` to run fewer tests.
- **It is not an index server.** A first question can wait for a language server to start and read the project.
- **Opening a Java project can leave Gradle running.** The Java language server imports a Gradle project through Gradle's own background process, which Code Belt did not start and does not stop. In our tests two idle ones outlived the server, with an idle limit of three hours, while `code-belt session status` counted no servers. `gradle --status` lists those of its own Gradle version. Another build may be using the same process, so check before you stop one.

## Check a result

The full benchmark suite is private. You can repeat the Cobra example above and the [small Markdown example](CONTRIBUTING.md#a-small-example-you-can-run) without access to the suite. If a result differs, include the revision, command, verdict and smallest counterexample.

## How it is built

[docs/system.html](docs/system.html) shows the layers, modules, domain model, operations and dependencies. It is generated from the source, from the recorded decisions and by Code Belt itself. Download it and open it in a browser; it loads nothing else.

## Contributing, security, licence

Start with [an issue](CONTRIBUTING.md). A report is enough. External PRs are optional reference examples and are closed unmerged. Maintainers implement changes independently.

[Agent guide](AGENTS.md) · [SECURITY.md](SECURITY.md) · [CHANGELOG.md](CHANGELOG.md)

[MIT](LICENSE), copyright Code Belt contributors. `vendor/specta-effect` is a patched copy of an MIT crate and keeps [its own licence](vendor/specta-effect/LICENSE). Release archives carry the notices of the crates built into the binary.
