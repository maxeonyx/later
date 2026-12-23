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
    this.#run = program.start()
    this.#listen()
  }

  tick(dt) {
    this.house.tick(dt)
    if (this.end) return
    if (this.#turning) this.#run.turn()
    if (this.#turning || this.house.answered) this.#listen()
  }

  /** Asking twice is the same as asking once. That's up to the program: it's really asked. */
  stop() {
    this.stopped = true
    if (this.end) return
    this.#run.stop()
    this.#listen()
  }

  /** The power goes. Nobody tidies up, because there's nobody left. */
  kill() {
    this.#run.kill()
    this.end = { how: 'killed' }
  }

  #listen() {
    for (;;) {
      for (const { id, why } of this.house.answers()) why ? this.#run.failed(id, why) : this.#run.done(id)
      const { events, end, turning } = this.#run.go()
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
