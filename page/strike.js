import { tokens } from './text.js'

const STRUCK = /^( *)\/\/ ?/

/**
 * Every line that could be struck out, or put back: where it is, and what the program is without it, or with it.
 * They're the promises to tidy up: `defer`, and `with`.
 */
export function strikes(text) {
  const lines = text.split('\n')
  const rewrite = (from, to, change) => lines.map((line, at) => at >= from && at <= to ? change(line) : line).join('\n')
  const found = []
  for (const [at, line] of lines.entries()) {
    const bare = line.replace(STRUCK, '$1')
    if (!/^ *(defer|with)\b/.test(bare)) continue
    const column = bare.search(/\S/)
    const last = ends(lines, at)
    if (last === null) continue
    if (bare !== line) {
      found.push({ at, column, length: line.trimEnd().length - column, struck: true, text: rewrite(at, last, line => line.replace(STRUCK, '$1')) })
    } else {
      found.push({ at, column, length: line.trimEnd().length - column, struck: false, text: rewrite(at, last, line => line.slice(0, column) + '// ' + line.slice(column)) })
    }
  }
  return found
}

/** The line where what starts on line `at` closes its last brace. `null` if it never does. */
function ends(lines, at) {
  const struck = STRUCK.test(lines[at])
  let deep = 0, opened = false
  for (let i = at; i < lines.length; i++) {
    if (struck && !STRUCK.test(lines[i])) return null
    for (const { text, kind } of tokens(struck ? lines[i].replace(STRUCK, '$1') : lines[i])) {
      if (kind !== 'mark') continue
      if (text === '{') { deep++; opened = true }
      if (text === '}') deep--
    }
    if (opened && deep <= 0) return i
  }
  return null
}
