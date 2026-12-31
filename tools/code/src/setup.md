<!-- code-belt:start -->
## Finding and changing code

- Use text search for literals, Git for history. For a syntax-only Rust outline use `code-belt show --stdin --language rust < file.rs`.
- For callers use `code-belt refs path#Name`. Only run `code-belt find Name` if the declaration is unknown. Batch deletion checks with `code-belt can-delete path#A path#B`. Read limits and gaps. Incomplete cannot prove absence.
- Check Rust examples with `cargo test --doc`. JS/TS extraction needs the TypeScript 6 bundle in `CODE_BELT_COMPONENTS_DIR`.
- Plan repeated edits before typing. Use `code-belt change rename path#Name NewName` for a name and `code-belt change rewrite --help` for a repeated shape. Read the preview, add `--apply`, then fix leftovers, comments and documents. Even failures can leave edits. Check the diff, verification and receipt. Run project tests.
<!-- code-belt:end -->
