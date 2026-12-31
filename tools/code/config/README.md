# Optional provider recipes

These JSON files are inputs for an explicitly selected provider, not another
workspace package. They do not install anything during Code Belt inspection.

## Angular templates

`angular-manifest.json` and `angular-lock.json` reproduce the Angular language
server 22.4.0-next.1 bundle admitted by `src/provider/angular.rs`. Use Node 22.23.2 and
npm 12.2.3. Select a new empty absolute directory outside the inspected project,
copy the files there as `package.json` and `package-lock.json` without changing
their bytes, and run the same `npm ci` command as the Svelte recipe below. The
result has 172 files, 52,871,768 bytes and tree digest
`d064bb64accdd9ed323a15a1466059440dece40d3b09558c2dd9c5ca4261e8b8`.

Set `CODE_BELT_ANGULAR_SERVER_DIR` to that absolute directory, and install the
`code-node` runtime as below. The server reads the project's own TypeScript
first and the bundle's when the project has none. It answers for the templates
of components when a member of an Angular class is renamed; it does not make
references, deletion or moves template-aware yet. Leave the variable unset when
this profile is not selected.

## JavaScript and TypeScript extractions, Vue, Astro and MDX renames

`components-manifest.json` and `components-lock.json` reproduce the TypeScript
6.0.3 server bundle admitted by `src/provider/components.rs`, with
`@vue/typescript-plugin` 3.4.3, `@astrojs/ts-plugin` 1.11.1 and
`@mdx-js/typescript-plugin` 0.1.4. Use Node 22.23.2 and npm 12.2.3, copy the
files into a new empty absolute directory as `package.json` and
`package-lock.json`, and run the same `npm ci` command as the Svelte recipe
below. The result has 2,821 files, 43,768,340 bytes and tree digest
`afa32367aa670c65faf217db21b297592cc5a838ce3eaac5011a077002bdb017`.

For `change list` on a JavaScript or TypeScript selection, this bundle adds extraction actions that tsrs does not provide. A point query covers one character. A wider selection without the bundle reports incomplete coverage.

Set `CODE_BELT_COMPONENTS_DIR` to that absolute directory, and install the
`code-node` runtime as below. TypeScript 7 has no plugin API, so this server
runs beside tsrs. When a TypeScript declaration is renamed in a workspace with
unread `.vue`, `.astro` or `.mdx` files, Code Belt takes its edits only when they
hold every edit of tsrs, and each must replace the old name. A Vue or Astro file
that its project holds then counts as read; a file that still spells the name
outside a string where no edit lands keeps its gap. Code Belt opens each such file
before the symbol's file, an Astro page as TSX, because a page that the project
loads first is parsed as plain TypeScript and loses the uses in its template.
When a TypeScript file moves, the same server repairs the imports of the unread
component files that its project holds. An MDX file keeps its gap, because
the plugin does not read prose or fenced code. A change that edits component
files is checked by the project's own `astro check` or `vue-tsc`, run with the
project's Node; an edited kind with no checker, and every MDX file, names a
checker gap. References and deletion are not component-aware: `refs` still names
an unread component file as a gap even where a rename edits it. A Nuxt
workspace without `.nuxt` (`nuxt prepare`) has no project that holds its pages,
so they stay unread.

## Svelte script definitions

`svelte-manifest.json` and `svelte-lock.json` reproduce the Svelte language
server 0.19.1 bundle admitted by `src/provider/svelte.rs`. Use Node 22.23.2 and
npm 12.2.3. Select a new empty absolute directory outside the inspected project,
then copy the files there as `package.json` and `package-lock.json` without
changing their bytes. From that directory run:

```sh
npm exec --yes --ignore-scripts --package=npm@12.2.3 -- \
  npm ci --ignore-scripts --omit=dev --omit=optional --bin-links=false \
  --no-audit --no-fund
```

Keep npm's cache and command logs outside the bundle. The result has 2,335 files,
52,882,064 bytes and tree digest
`615bd8eb662cc79f6fcfe96954952bf10194f9f940bb6a03c9f8f0be665c612d`.
The existing verifier checks the full tree, not just the entry script. No
lifecycle scripts or executable links are required. An offline npm cache can
use the same lock with `--offline`; the same bundle admission still applies.

Set `CODE_BELT_SVELTE_SERVER_DIR` to that absolute directory for the Code Belt process or
its MCP host. Code Belt also requires its separately admitted `code-node` 22.23.2
program in the shared program store; the Node used to reproduce this recipe
does not automatically provision it. Install that runtime explicitly from
the Code Belt source root. Add `fallow` after `code-node` to install both programs.

```sh
cargo run --locked -p ait-release --example code-belt-setup -- code-node
```

The setup command checks the complete selection before any download. An empty
selection prints help. It downloads only the selected archives and verifies
their sizes and digests using the shared release installer. Rerunning it
reuses verified executables. It does not install the npm bundle or select a
framework profile.

This profile supplies definition lookup inside Svelte scripts. It does not
claim complete template reference or framework-generated entry-point coverage.
Leave the variable unset when this profile is not selected. Use call-scoped
sessions, or a separate explicitly configured keeper directory per environment
profile. Changing this variable does not reconfigure an already running keeper.
