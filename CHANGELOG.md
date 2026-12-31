# Changes

## 0.3.0

Initial release candidate. See [how it compares with four other tools](README.md#how-it-compares) and [a worked rename with its limits](README.md#one-rename-13635-edits-one-recovery-receipt).

- **Questions:** where a name is declared, what refers to it, what it uses, whether it can be deleted, what a folder leaves unused and what a change can reach, for TypeScript, JavaScript, Rust, Python, Go, Java and Ruby. Support differs by operation and language; the README's figure shows it.
- **Changes:** rename, move, delete, replace, rewrite by pattern, organise imports and many edits in one call. Preview first. An applied edit can remain after a failed check. Review the diff and keep its receipt for recovery.
- **Verdicts:** an answer that could not look everywhere says `incomplete` and names each place. It is never shown as nothing.
- **Selection coverage:** JavaScript and TypeScript action lists name the optional extraction provider when it is missing. Import actions remain visible.
- **Rust:** `refs`, `can-delete` and `reach` also ask about nested Cargo workspaces, such as `fuzz` or an example with its own `Cargo.toml`. Identifiers in documentation fences are checked, and unresolved ones need review. An answer covers one platform at a time, and names the code that it left out.
- **TypeScript:** `refs` on an interface lists its implementers. A project whose shared base config is not installed no longer stops a change elsewhere in the repository.
- **Python:** a line that builds a name at run time is named in the answer. `code-belt-setup python` installs the pinned type checker and the Node.js that it needs.
- **Surfaces:** a command line, an MCP and JSON-RPC server, a TypeScript client and a small Python client.
- **Known limit, Java:** importing a Gradle project can leave Gradle's own background process running after the session ends. [What to check](README.md#what-it-cannot-do).
- `code-belt setup` says what a project needs, and writes guidance for its agents only when asked.
- Rust caller lookup follows written import aliases and checks candidate bindings with rust-analyzer. The two script clients include a cross-check for an incoming list against specific callers.
- The encapsulation probe includes CommonJS object exports and conditional writes. It reports unknown consumers separately.
- `probe-runtime` compares recorded debugger replies offline, preserving missing and ambiguous observations. An optional [Node Inspector example](https://github.com/aitonydev/code-belt/blob/v0.3.0/tools/code/examples/recipes/node-inspector.md) records a real stop in a fixed sample.

Numbers below 0.3.0 were used only in development.
