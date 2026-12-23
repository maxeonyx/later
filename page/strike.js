import { tokens } from './text.js'

// `# ` goes in the space before the line where there's any, so that striking a line out doesn't move it, and `#` where there isn't.
const STRUCK = /^ *#/
const strike = (line, column) => column < 2 ? '#' + line : (line.slice(0, column - 2).padEnd(column - 2) + '# ' + line.slice(column)).trimEnd()
/** `first` is the first line that was struck out along with this one, which says how they were. */
const back = (line, first) => /^#[^ ]/.test(first) ? line.slice(1) : line.replace(/^( *)# ?/, '$1  ').replace(/^ +$/, '')

/**
 * Everything that can be struck out, or put back: the lines it's on, what the program is without it, or with it,
 * and whether it's a promise to tidy up (`defer`, or `with`).
 */
export function strikes(text) {
  const lines = text.split('\n')
  const found = []
  for (let at = 0; at < lines.length; at++) {
    const struck = STRUCK.test(lines[at])
    const bare = struck ? back(lines[at], lines[at]) : lines[at]
    const column = bare.search(/[^\s})\]]/)
    const last = ends(lines, at, struck)
    if (column < 0 || /^\s*[})\]]/.test(bare) || last === null) continue
    const change = line => struck ? back(line, lines[at]) : strike(line, column)
    found.push({
      at, last, struck,
      promise: /^ *(defer|with)\b/.test(bare),
      marks: lines.slice(at, last + 1).map(line => {
        const from = line.search(struck ? /[^\s#]/ : /\S/)
        return from < 0 ? { from: 0, length: 0 } : { from, length: line.trimEnd().length - from }
      }),
      text: lines.map((line, i) => i >= at && i <= last ? change(line) : line).join('\n'),
    })
    if (struck) at = last
  }
  return found
}

/** The line where what starts on line `at` has closed all it opened. `null` if it never does. */
function ends(lines, at, struck) {
  let deep = 0
  for (let i = at; i < lines.length; i++) {
    if (struck && !STRUCK.test(lines[i])) return null
    for (const { text, kind } of tokens(struck ? back(lines[i], lines[at]) : lines[i])) {
      if (kind !== 'mark') continue
      if ('{(['.includes(text)) deep++
      if ('})]'.includes(text)) deep--
    }
    if (deep <= 0) return i
  }
  return null
}
