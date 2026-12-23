/** A program running in a house. This only carries words: what's asked for one way, and what's been done the other. */
export class Visit {
  /** `null` until it's over. */
  end = null
  stopped = false
  #turning = false
  #run

  constructor(program, house, hear = () => {}) {
    this.program = program
    this.house = house
    /** Told where the program is. */
    this.hear = hear
    this.#run = program
    this.#run = this.#ask('start')
    this.#listen()
  }

  tick(dt) {
    this.house.tick(dt)
    if (this.end) return
    if (this.#turning) this.#ask('turn')
    if (this.#turning || this.house.answered) this.#listen()
  }

  /** Asking twice is the same as asking once. That's up to the program: it's really asked. */
  stop() {
    this.stopped = true
    if (this.end) return
    this.#ask('stop')
    this.#listen()
  }

  /** The power goes. Nobody tidies up, because there's nobody left. */
  kill() {
    this.#ask('kill')
    this.end = { how: 'killed' }
  }

  /** If the interpreter breaks, that's the end of the program, and the house stays as it was left. */
  #ask(what, ...rest) {
    try {
      return this.#run?.[what](...rest)
    } catch (error) {
      console.error(error)
      this.end = { how: 'failed', message: `The interpreter broke: ${error.message}.` }
    }
  }

  #listen() {
    for (;;) {
      for (const { id, why } of this.house.answers()) why ? this.#ask('failed', id, why) : this.#ask('done', id)
      if (this.end) return
      const told = this.#ask('go')
      if (!told) return
      const { events, end, turning } = told
      for (const event of events) {
        if (event.is === 'say') this.house.tell(event)
        else if (event.is === 'forget') this.house.forget(event.id)
        else this.hear(event)
      }
      this.end = end
      this.#turning = turning
      if (events.length === 0) return
    }
  }
}
