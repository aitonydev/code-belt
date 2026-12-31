// A stand-in for @tailwindcss/oxide 4: it scans every file under the project that its sources name,
// stylesheets included, and gives each word of it as a candidate, at its UTF-16 position, as
// JavaScript counts it. A word that ends a statement keeps its `;`, so it is no utility: the real
// scanner drops the last utility of an @apply in the same way.
const fs = require('node:fs')
const path = require('node:path')

const walk = (folder) =>
  fs.readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    if (entry.name === 'node_modules') return []
    const found = path.join(folder, entry.name)
    return entry.isDirectory() ? walk(found) : [found]
  })

class Scanner {
  constructor({ sources }) {
    this.sources = sources
    this.files = []
  }
  scan() {
    this.files = this.sources.flatMap((source) => walk(source.base))
    return []
  }
  getCandidatesWithPositions({ file }) {
    const text = fs.readFileSync(file, 'utf8')
    return [...text.matchAll(/[^\s"'`<>=]+/g)].map((word) => ({ candidate: word[0], position: word.index }))
  }
}
module.exports = { Scanner }
