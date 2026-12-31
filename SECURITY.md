# Security

## Reporting a vulnerability

Use **Security → Report a vulnerability** on [aitonydev/code-belt](https://github.com/aitonydev/code-belt/security/advisories/new). It reaches the maintainers privately. Do not open a public issue for a vulnerability, and never put secrets or private source into a report.

If the private form is unavailable, write to [me@aitony.dev](mailto:me@aitony.dev) and ask for a private channel. Leave out all details of the vulnerability until you have one.

Include the version (`code-belt --version`), the operating system, the command, the language server and its version, and a small reproducer with made-up data. Say what Code Belt did and what it should have done.

This is a small project: expect a first reply within two weeks. There is no bounty. Fixes go into the latest 0.x release; older releases are not patched.

## What to assume

- **Opening a project is like running its developer tools.** Language servers, build scripts, proc macros, compile and type checks and framework plugins can execute code from the workspace. A plan, without `--apply`, can too: a Python rename or move runs the project's own black, isort or ruff from its environment, and a Java rename, move or action in a project whose pom names spring-javaformat or Spotless runs that Maven plugin, offline, on a copy of the edited files. Inspect an unfamiliar repository in a disposable machine or container with no credentials.
- **Answers contain your source.** Send them only to a client you would show the source to. Secret redaction is a best effort, not a guarantee.
- **The MCP server has your user's access.** It reads what you can read. Without `--allow-changes` it lists no command that edits files, but reading can still start the tools above. Do not put it behind a network bridge without authentication.
- **A checker can miss behaviour changes.** Verification can fail after files have changed. Inspect the diff and receipt before retrying or recovering. Keep the work under version control. If an answer is `incomplete`, or a recovery reports unsettled files, stop and look before you continue.
- **Close other writers before you apply or recover.** Code Belt refuses a file that changed since it read it. It replaces a file, so a program that already holds the old file open can still save into it afterwards. That save succeeds and is not in the file you see. Use a separate worktree when somebody else is editing. A batch is planned as a whole, but a write that fails part of the way leaves the earlier files changed: keep the receipt.
- **Kept sessions.** By default a question that needs a language server leaves one running, under your own user, for later questions. It stops after a time without questions. `code-belt session status` lists them, `code-belt session stop` ends them, and `--sessions call` or `CODE_BELT_SESSIONS=call` starts none that outlives the command.
- **Downloads.** Code Belt installs nothing by itself. `code-belt-setup` downloads only the programs you name, and verifies their size and digest before use.
