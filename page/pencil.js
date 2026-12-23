import { strikes } from './strike.js'

/** The lines that can be struck out. A tap does it, or a finger drawn along one. */
export class Pencil {
  #element
  #write
  /** The line that's just been changed, which is seen being drawn. */
  #just = null
  #traced = 0

  /** `write` is given what the program says afterwards. */
  constructor(element, write) {
    this.#element = element
    this.#write = write
  }

  set(words) {
    this.#element.replaceChildren(...strikes(words).map(line => this.#button(line)))
    this.#just = null
  }

  /** Draws along one of the lines and lets it go again, a different one each time. */
  trace() {
    const button = this.#element.children[this.#traced++ % this.#element.children.length]
    button?.classList.add('traced')
    button?.addEventListener('animationend', () => button.classList.remove('traced'), { once: true })
  }

  #button({ at, column, length, struck, text }) {
    const button = document.createElement('button')
    button.type = 'button'
    button.setAttribute('aria-pressed', struck)
    button.setAttribute('aria-label', `Strike out line ${at + 1}`)
    button.style.cssText = `--line: ${at}; --column: ${column}; --length: ${length}`
    button.append(document.createElement('i'))
    if (this.#just?.at === at) {
      button.classList.add('just')
      button.style.setProperty('--from', this.#just.from)
    }
    const change = from => {
      this.#just = { at, from }
      this.#write(text)
    }

    let from = null, drawn = null
    button.addEventListener('pointerdown', event => {
      if (event.button !== 0) return
      from = event.clientX
      drawn = null
    })
    button.addEventListener('pointermove', event => {
      if (from === null || struck || drawn === null && Math.abs(event.clientX - from) < 8) return
      button.setPointerCapture(event.pointerId)
      const box = button.getBoundingClientRect()
      drawn = Math.min(1, Math.max(0, (event.clientX - box.left) / box.width))
      button.style.setProperty('--drawn', drawn)
    })
    for (const kind of ['pointerup', 'pointercancel']) {
      button.addEventListener(kind, () => {
        const done = kind === 'pointerup' && from !== null && (drawn === null || drawn > 0.4)
        from = null
        button.style.removeProperty('--drawn')
        if (done) change(drawn ?? 0)
      })
    }
    button.addEventListener('click', event => {
      if (event.detail === 0) change(0)
    })
    return button
  }
}
