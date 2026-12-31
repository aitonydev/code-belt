# Contributing to Code Belt

**Start with an issue. A clear report is a complete contribution.** We welcome bugs, confusing answers, counterexamples, performance reports and feature requests. Search open and closed issues first. Add new evidence to an existing report if it describes the same problem.

For a possible vulnerability, follow [private reporting](SECURITY.md). Never publish credentials, private source, chat histories or unredacted traces.

## How we use feedback

For now, maintainers write and ship all changes to this repository, including documentation. We use reports to decide priorities, design fixes and build regression tests. We do not merge, cherry-pick or copy external patches. This keeps review manageable and gives the team responsibility for every change it maintains. The [MIT licence](LICENSE) lets you use, modify and distribute your own version independently.

An issue can stand alone. If a working example explains something the report cannot, you may open **one optional reference PR** alongside it. Start its title with `[Reference]`, put `Related to #123` in the description and link back from the issue. Avoid auto-closing keywords. We close these PRs unmerged, even when the example is excellent. The issue remains the place for decisions and follow-up. Please wait for a maintainer before doing more work. We may close duplicates, unverifiable reports and unsolicited batches without reviewing the code.

## Show us what happened

A short, copyable example usually beats a long explanation. No patch, build or full test suite is required to report a problem.

1. Give the goal and impact in one sentence. For a feature, show the task, the current workaround and an example of the answer you need.
2. For a bug, include `code-belt --version`, OS and architecture, relevant provider versions and the interface used. Give a public revision or the smallest safe files, starting folder and exact steps.
3. Show the expected and observed results side by side. Include the verdict, exit status where available and the first relevant gap. For a missed reference, point to the exact line and explain how you know it is a use. A compiler result, failing test or independently checked fixture helps.
4. For edits, use a disposable copy. Include the preview, small diff, verification and recovery outcome if tried. For timing, compare equal results on the same input and machine, with sample count and cold or warm state.
5. If seeing it helps, attach a cropped image or short side-by-side video directly to the issue. Label the builds, give the timestamp to watch and put the key result in text. Check every frame for private information. Synthetic data is best.

### A small example you can run

In an empty directory, with Code Belt on PATH, run the following in a POSIX shell.

```sh
printf '# Install\n' > guide.md
printf '[Install](guide.md#install)\n' > index.md
printf '[Elsewhere](other.md#install)\n' > other.md
code-belt refs 'guide.md#install'
echo "$?"
```

Only the link at `index.md:1:11` points to this heading. The other file uses the same fragment in a different document. The expected result is one format reference, no gaps and exit 0. If your result differs, paste the first few lines and say what changed. This is a working example, not a known bug.

## If you include a reference implementation

Keep the diff to one cause. Explain the mechanism, alternatives and limits. Follow the surrounding language, formatting, naming, comments and module boundaries. Preserve local idioms. Add a short explanation in the project's working language when useful. Translation is welcome and optional.

Show what fails before the change, what passes afterwards and a nearby case that must stay unchanged. Give exact commands, counts and anything untested. Include a minimal regression test where possible. Explain new dependencies and their licences. Share only material you have permission to publish.

### Challenge a published result

A single counterexample is useful. Name the project revision, operation, selected provider and workspace root. Show one site that should change, one nearby look-alike that must stay untouched and how you distinguished them. Include a failed first attempt even if a later run succeeds. For recovery, say whether a later save survived. You do not need to upload a repository or an entire plan.

For comparisons, give both tools the same checkout, scope and preparation. Separate a returned edit list from an applied, checked and recovered change. Report missing, unexpected and unexamined sites, the number of runs and any timeouts. Compare speed only for equivalent outcomes.

### Local checks for a code example

Rust 1.100.0 is pinned in `rust-toolchain.toml`. From the source root, with [cargo-nextest](https://nexte.st) installed, run the relevant checks and report their scope.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo nextest run --locked -p code-belt -p code-contract
```

The default suite excludes provider process tests. List them with `cargo nextest list --locked --profile push -p code-belt`. Install what a case needs and select it with `cargo nextest run --locked --profile push -p code-belt -E 'test(NAME)'`.

The Rust contract in `tools/code/contract/src` owns requests and replies. Run `cargo run --locked -p code-contract --example code-generate` after changing it. Keep generated files generated, adapters thin and meaning with the language server. Exercise the CLI and MCP for a change visible on both.

## Working with an agent

You are responsible for checking the report, even if an agent wrote it. Read the diff, run the reproduction and tell us what you personally verified. Identify generated or unverified claims. Please send one report per distinct problem and avoid automated submissions. [Agent instructions](AGENTS.md) cover safe reproduction and handoff.
