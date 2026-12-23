import { House } from './house.js'
import { Visit } from './visit.js'

/** How far each house's clock goes at a time, in seconds. */
const STEP = 1 / 20
/** The moments are this far apart, or further if that would be more than `MOST` houses. */
const APART = 0.25
const MOST = 100

/** A house of its own, where the program's stopped at `at`. */
class Moment {
  house = new House()
  #visit = null

  constructor(program, at) {
    this.program = program
    this.at = at
  }

  tick() {
    this.#visit ??= new Visit(this.program, this.house)
    if (!this.#visit.stopped && this.house.now >= this.at) this.#visit.stop()
    this.#visit.tick(STEP)
  }
}

/** One for every moment the program could be stopped at, in order. */
export function moments(program) {
  const whole = new Visit(program, new House())
  while (!whole.end && whole.house.now < APART * MOST) whole.tick(STEP)
  const length = whole.house.now
  const count = Math.max(1, Math.min(MOST, Math.ceil(length / APART)))
  return Array.from({ length: count }, (_, i) => new Moment(program, length * (i + 0.5) / count))
}

/** How many ticks the houses need to catch up with `now`. */
export const ticks = (from, to) => Math.floor(to / STEP) - Math.floor(from / STEP)
