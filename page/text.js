// The program's own text, which lights up where it's running.

const TOKEN = /(#[^\n]*)|("(?:\\.|[^"\\\n])*"?)|([A-Za-z_][\w-]*)|(\d+)|(\s+)|(.)/g
const KINDS = ['aside', 'words', 'name', 'number', 'gap', 'mark']
const KEYWORDS = new Set(['defer', 'nursery', 'spawn', 'await', 'fn', 'let', 'mut', 'if', 'else', 'loop', 'break', 'continue', 'return', 'with', 'as'])

/** Every token, how deep in braces it is, and for a brace, where its other half is. */
export function tokens(text) {
  const found = []
  const open = []
  for (const match of text.matchAll(TOKEN)) {
    const token = { text: match[0], start: match.index, end: match.index + match[0].length, kind: KINDS[match.slice(1).findIndex(part => part !== undefined)] }
    if (KEYWORDS.has(token.text)) token.kind = 'keyword'
    if (token.text === '}' && open.length) {
      token.pair = open.pop()
      token.pair.pair = token
    }
    token.depth = open.length
    if (token.text === '{') open.push(token)
    found.push(token)
  }
  return found
}

export class Lit {
  #tokens = []
  /** What each task is at. */
  #at = new Map()

  constructor(element) {
    this.element = element
  }

  set(text) {
    this.#at.clear()
    this.#tokens = tokens(text)
    this.element.replaceChildren(...this.#tokens.map(token => {
      if (token.kind === 'gap') return token.text
      token.element = document.createElement('span')
      token.element.className = token.kind
      token.element.textContent = token.text
      return token.element
    }), '\n')
  }

  hear({ is, task, start, end }) {
    if (is === 'at') {
      this.#show(this.#at.get(task) ?? [], 'been')
      const here = this.#outer(start, end)
      this.#show(here, 'now')
      this.#at.set(task, here)
    } else if (is === 'back') {
      const around = this.#tokens.findLast(token => token.text === '{' && token.start < start && token.pair?.start >= end)
      this.#show(this.#between(end, around ? around.pair.start : Infinity), '')
      const here = this.#between(start, end).filter(token => token.depth === (around ? around.depth + 1 : 0))
      this.#show(here, 'now')
      this.#at.set(task, here)
    } else {
      const line = this.#tokens.findLast(token => token.end <= start && token.text.includes('\n'))
      this.#show(this.#between(line ? line.end : 0, end), '')
    }
  }

  /** Marks what's wrong. */
  blame(faults) {
    for (const { element } of this.#tokens) element?.removeAttribute('data-wrong')
    for (const { start, end } of faults) {
      for (const { element } of this.#outer(start, end)) element.dataset.wrong = ''
    }
  }

  clear() {
    this.#at.clear()
    this.#show(this.#tokens, '')
  }

  /** Without what's inside its braces. */
  #outer(start, end) {
    const between = this.#between(start, end)
    return between.filter(token => token.depth === between[0].depth)
  }

  #between(start, end) {
    return this.#tokens.filter(token => token.element && token.start >= start && token.end <= end)
  }

  #show(tokens, how) {
    for (const { element } of tokens) {
      if (!element) continue
      element.dataset.lit = how
      if (how) element.dataset.seen = ''
    }
  }
}
