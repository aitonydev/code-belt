// Runs inside the project's own Tailwind v4 and prints one JSON document: the utilities of the
// project's source files, each with the theme variables it reads. Code Belt runs it with the workspace
// as the working folder, the stylesheet that imports tailwindcss as its first argument and, when a
// class built at run time may be a utility of a theme token, the tokens asked about after it.
import { createRequire } from 'node:module'
import { existsSync, readFileSync, realpathSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'

const root = process.cwd()
const [entry, ...tokens] = process.argv.slice(1)
// Package managers that nest dependencies (pnpm) leave @tailwindcss/node reachable only from the
// package that depends on it, so each of these is tried as a place to resolve from.
// Files whose own text may hold an @apply.
const STYLE_EXTENSIONS = new Set(['css', 'pcss', 'postcss', 'scss', 'sass', 'less', 'svelte', 'vue', 'astro'])
const PLUGINS = ['@tailwindcss/postcss', '@tailwindcss/vite', '@tailwindcss/cli']

const anchors = [join(root, 'package.json')]
for (const plugin of PLUGINS) {
  try {
    anchors.push(realpathSync(createRequire(anchors[0]).resolve(plugin)))
  } catch {}
}

function fromProject(name) {
  for (const anchor of anchors) {
    try {
      return createRequire(anchor)(name)
    } catch (error) {
      if (error.code !== 'MODULE_NOT_FOUND') throw error
    }
  }
  return undefined
}

function unavailable(reason) {
  console.log(JSON.stringify({ unavailable: reason }))
  process.exit(0)
}

function installed() {
  const tailwind = fromProject('tailwindcss/package.json')
  if (!tailwind) {
    unavailable(`tailwindcss cannot be found from ${root}: install the project's dependencies with its package manager`)
  }
  if (Number.parseInt(tailwind.version, 10) < 4) {
    unavailable(`the project uses Tailwind ${tailwind.version}; Code Belt reads Tailwind v4 only, and v3 is not read`)
  }
  const node = fromProject('@tailwindcss/node')
  const oxide = fromProject('@tailwindcss/oxide')
  if (!node || !oxide) {
    unavailable('@tailwindcss/node and @tailwindcss/oxide are not installed: install @tailwindcss/postcss, @tailwindcss/vite or @tailwindcss/cli, which bring them')
  }
  return { version: tailwind.version, node, oxide }
}

// Tailwind finds sources from the folder of the project that builds the stylesheet: the nearest
// folder at or above the stylesheet that holds a package.json.
const projectOf = (folder) => (folder === root || existsSync(join(folder, 'package.json')) ? folder : projectOf(dirname(folder)))

async function read({ version, node, oxide }) {
  const css = readFileSync(resolve(root, entry), 'utf8')
  const base = dirname(resolve(root, entry))
  const system = await node.__unstable__loadDesignSystem(css, { base })
  const compiler = await node.compile(css, { base, onDependency() {} })
  const roots = compiler.root === 'none' ? [] : [compiler.root === null ? { base: projectOf(base), pattern: '**/*' } : compiler.root]
  const scanner = new oxide.Scanner({ sources: [...roots, ...compiler.sources].map((source) => ({ ...source, negated: false })) })
  scanner.scan()

  // A theme value that holds var() is inlined into the CSS of its utilities, which hides which
  // variable the utility read. Clearing the INLINE flag (1) before any CSS is made names it.
  const theme = system.theme
  if (!(theme.values instanceof Map)) unavailable(`Tailwind ${version} does not expose its theme values`)
  for (const value of theme.values.values()) value.options &= ~1
  const known = new Set([...theme.entries()].map(([name]) => name))

  // Some utilities and variants read a theme value without leaving a var() of it in their CSS: a
  // shadow is rebuilt around its color, and a breakpoint becomes the width of a media query. The
  // theme lookups that Tailwind makes name the first; a value that stands in a query names the
  // second.
  const looked = new Set()
  const keysOf = (name, namespaces) =>
    namespaces.flatMap((namespace) => (name === null ? [namespace] : [`${namespace}-${name}`, `${namespace}-${String(name).replaceAll('.', '_')}`]))
  for (const method of ['resolve', 'resolveValue', 'resolveWith']) {
    const original = theme[method]
    theme[method] = function (name, namespaces, ...rest) {
      keysOf(name, namespaces).filter((key) => known.has(key)).forEach((key) => looked.add(key))
      return original.call(this, name, namespaces, ...rest)
    }
  }
  const get = theme.get
  theme.get = function (keys) {
    keys.filter((key) => known.has(key)).forEach((key) => looked.add(key))
    return get.call(this, keys)
  }
  const meaningful = ([, { value }]) => typeof value === 'string' && value.length >= 3 && /[a-z%#]/i.test(value)
  const valued = [...theme.values].filter(meaningful)
  // A token that only names another variable (`--color-background: var(--background)`) is collapsed
  // into that variable in the CSS of its utilities, so the CSS holds its value and no var() of it.
  const aliases = valued.filter(([, { value }]) => /^var\(--[\w-]+\)$/.test(value))

  // A configured prefix (`@import "tailwindcss" prefix(tw)`) renames each theme variable in the
  // design system (`--tw-color-brand`), where the stylesheet declares `--color-brand`.
  const bare = (name) => (system.theme.prefix ? name.replace(`--${system.theme.prefix}-`, '--') : name)
  const memo = new Map()
  const variablesOf = (candidate) => {
    if (!memo.has(candidate)) {
      looked.clear()
      const css = system.parseCandidate(candidate).length > 0 ? (system.candidatesToCss([candidate])[0] ?? '') : ''
      const read = [...css.matchAll(/var\((--[\w-]+)/g)].map((found) => found[1])
      const queries = [...css.matchAll(/@(?:media|container|supports)\s*([^{]*)\{/g)].map((found) => found[1]).join(' ')
      const inlined = queries === '' ? [] : valued.filter(([, { value }]) => queries.includes(value)).map(([name]) => name)
      const aliased = aliases.filter(([, { value }]) => css.includes(value)).map(([name]) => name)
      memo.set(candidate, [...new Set([...read, ...looked, ...inlined, ...aliased])].filter((name) => known.has(name)).map(bare))
    }
    return memo.get(candidate)
  }

  const uses = new Map()
  const note = (file, position, candidate) => {
    const variables = variablesOf(candidate)
    if (variables.length === 0) return
    const name = file.startsWith(`${root}/`) ? file.slice(root.length + 1) : file
    uses.set(`${name}\0${position}\0${candidate}`, { file: name, position, candidate, variables })
  }
  // The scanner drops the last utility of an @apply, so each word of one is read as a candidate.
  const applied = (file) => {
    for (const apply of readFileSync(file, 'utf8').matchAll(/@apply\s+([^;{}]*)/g)) {
      const start = apply.index + apply[0].length - apply[1].length
      for (const word of apply[1].matchAll(/\S+/g)) {
        const important = word[0].startsWith('!') ? 1 : 0
        note(file, start + word.index + important, word[0].slice(important))
      }
    }
  }
  for (const file of scanner.files) {
    const extension = file.split('.').pop()
    for (const { candidate, position } of scanner.getCandidatesWithPositions({ file, extension })) note(file, position, candidate)
    if (STYLE_EXTENSIONS.has(extension)) applied(file)
  }
  // For each token, every utility and variant that Tailwind lists and that reads it: the names that
  // a class built at run time may spell. Variants are listed as `name:`. A project's configured
  // prefix (`@import "tailwindcss" prefix(tw)`) comes first in each candidate that Tailwind parses.
  // Each candidate is read once, for all the tokens.
  const reaching = () => {
    const prefix = system.theme.prefix ? `${system.theme.prefix}:` : ''
    const heads = Object.fromEntries(tokens.map((token) => [token, []]))
    const note = (head, candidate) => {
      for (const variable of variablesOf(`${prefix}${candidate}`)) heads[variable]?.push(head)
    }
    for (const [name] of system.getClassList()) note(name, name)
    for (const { name, hasDash, values } of system.getVariants()) {
      const spelled = values.length === 0 ? [name] : [name, ...values.map((value) => `${name}${hasDash ? '-' : ''}${value}`)]
      for (const variant of spelled) note(`${variant}:`, `${variant}:flex`)
    }
    return heads
  }
  return { version, uses: [...uses.values()], ...(tokens.length > 0 ? { reaching: reaching() } : {}) }
}

try {
  console.log(JSON.stringify(await read(installed())))
} catch (error) {
  unavailable(`Tailwind could not read ${entry}: ${String(error?.message ?? error).split('\n')[0]}`)
}
