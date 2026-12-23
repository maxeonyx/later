import { strikes } from './strike.js'

/** Strikes lines out. A finger drawn along any of them does it, and for a promise to tidy up, a tap does too. */
export class Pencil {
  #page
  #marks
  #write
  #lines = []
  /** What's just been changed, which is seen being drawn. */
  #just = null
  #traced = 0
  /** What a finger's doing. */
  #stroke = null

  /** `page` is what the text's in, and `marks` is over it. `write` is given what the program says afterwards. */
  constructor(page, marks, write) {
    this.#page = page
    this.#marks = marks
    this.#write = write
    page.addEventListener('pointerdown', event => this.#down(event))
    page.addEventListener('pointermove', event => this.#move(event))
    page.addEventListener('pointerup', event => this.#up(event))
    page.addEventListener('pointercancel', () => this.#lift())
    // What's been a stroke isn't a tap on the text as well.
    page.addEventListener('touchend', event => { if (this.#page.dataset.stroked && event.cancelable) event.preventDefault() })
  }

  set(words) {
    this.#lift()
    this.#lines = strikes(words)
    this.#marks.replaceChildren(...this.#lines.filter(line => line.promise || line.struck).map(line => this.#button(line)))
    this.#just = null
  }

  /** Draws along one of the promises and lets it go again, a different one each time. */
  trace() {
    const open = this.#marks.querySelectorAll('[aria-pressed="false"]')
    const button = open[this.#traced++ % open.length]
    button?.classList.add('traced')
    button?.querySelector('i').addEventListener('animationend', () => this.still(), { once: true })
  }

  still() {
    for (const button of this.#marks.querySelectorAll('.traced')) button.classList.remove('traced')
  }

  #button(line) {
    const { at, marks, struck } = line
    const button = document.createElement('button')
    button.type = 'button'
    button.setAttribute('aria-pressed', struck)
    button.setAttribute('aria-label', `Strike out line ${at + 1}`)
    button.style.cssText = `--line: ${at}; --column: ${marks[0].from}; --length: ${marks[0].length}`
    button.append(...marks.map(({ from, length }, row) => {
      const mark = document.createElement('b')
      mark.style.cssText = `--row: ${row}; --column: ${from - marks[0].from}; --length: ${length}`
      return mark
    }), document.createElement('i'))
    if (this.#just?.at === at) {
      button.classList.add('just')
      button.style.setProperty('--from', this.#just.from)
    }
    // From a keyboard.
    button.addEventListener('click', event => { if (event.detail === 0) this.#change(line, 0) })
    line.button = button
    return button
  }

  #change(line, from) {
    this.#just = { at: line.at, from }
    this.#write(line.text)
  }

  /** How many lines down a finger is. */
  #row(event) {
    return (event.clientY - this.#page.getBoundingClientRect().top) / parseFloat(getComputedStyle(this.#page).lineHeight)
  }

  #down(event) {
    this.#lift()
    this.#page.dataset.stroked = ''
    const button = event.target.closest('button')
    // A mouse selects text, unless it's on a promise.
    if (event.button !== 0 || event.pointerType === 'mouse' && !button) return
    const row = this.#row(event)
    const under = this.#lines.find(({ at, last, struck }) => row >= at && row < (struck ? last : at) + 1)
    // A finger's wider than a line.
    const near = this.#lines.find(({ at, promise, struck }) => (promise || struck) && Math.abs(row - at - 0.5) < 0.8)
    this.#stroke = { pointer: event.pointerId, x: event.clientX, under, tapped: under?.promise || under?.struck ? under : near, drawn: null }
  }

  #move(event) {
    const stroke = this.#stroke
    if (stroke?.pointer !== event.pointerId || !stroke.under || stroke.under.struck) return
    if (stroke.drawn === null && Math.abs(event.clientX - stroke.x) < 8) return
    const { under } = stroke
    if (stroke.drawn === null) {
      this.#page.setPointerCapture(event.pointerId)
      if (!under.button) this.#marks.append(this.#button(under))
    }
    const { left, width } = under.button.getBoundingClientRect()
    stroke.drawn = Math.min(1, Math.max(0, (event.clientX - left) / width))
    under.button.style.setProperty('--drawn', stroke.drawn)
  }

  #up(event) {
    const { pointer, under, tapped, drawn } = this.#stroke ?? {}
    if (pointer !== event.pointerId) return
    this.#lift()
    if (drawn !== null) this.#page.dataset.stroked = 'yes'
    if (drawn > 0.4) this.#change(under, drawn)
    if (drawn !== null || !tapped) return
    this.#page.dataset.stroked = 'yes'
    this.#change(tapped, 0)
  }

  /** The finger's gone, and what it drew goes with it. */
  #lift() {
    const { under } = this.#stroke ?? {}
    this.#stroke = null
    if (!under?.button) return
    under.button.style.removeProperty('--drawn')
    if (!under.promise && !under.struck) {
      under.button.remove()
      under.button = null
    }
  }
}
