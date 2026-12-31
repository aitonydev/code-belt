// A stand-in for @tailwindcss/node 4: the calls that Code's scan.mjs makes, over three utilities
// (bg-NAME, text-NAME with an optional /opacity, shadow-NAME) that read a theme value. bg and text
// leave a var() of --color-NAME in their CSS; shadow-NAME looks --shadow-NAME up in the theme and
// leaves no var(), as Tailwind's shadows do. It lists those utilities as its class list.
const known = ['--color-brand', '--color-unused', '--color-gap', '--shadow-soft', '--color-shared', '--color-alias']
// --color-alias only names another variable, which Tailwind collapses it into: its utilities leave
// var(--base) and no var() of the token.
const valueOf = (name) => (name === '--color-alias' ? 'var(--base)' : 'red')
module.exports = {
  async __unstable__loadDesignSystem() {
    const theme = {
      values: new Map(known.map((name) => [name, { options: 1, value: valueOf(name) }])),
      entries: () => known.map((name) => [name, { value: valueOf(name), options: 0 }]),
      get: (keys) => keys.map((key) => theme.values.get(key)?.value ?? null).find((value) => value !== null) ?? null,
    }
    return {
      theme,
      getClassList: () =>
        known.flatMap((name) =>
          name.startsWith('--shadow-') ? [[`shadow-${name.slice(9)}`, {}]] : [[`bg-${name.slice(8)}`, {}], [`text-${name.slice(8)}`, {}]],
        ),
      getVariants: () => [],
      parseCandidate: (candidate) => (/^(bg|text|shadow)-[a-z]+(\/\d+)?$/.test(candidate) ? [candidate] : []),
      candidatesToCss: ([candidate]) => {
        const [kind, name] = candidate.split('/')[0].split('-')
        if (kind === 'shadow') return [`.x { box-shadow: ${theme.get([`--shadow-${name}`])} }`]
        return [`.x { color: ${name === 'alias' ? 'var(--base)' : `var(--color-${name})`} }`]
      },
    }
  },
  async compile() {
    return { root: null, sources: [] }
  },
}
