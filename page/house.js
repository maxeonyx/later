// A kitchen. It does what it's told, in its own time, and knows nothing of who's telling it.
// Whatever's left on stays on.

const within = x => Math.min(1, Math.max(0, x))
const toward = (x, to, by) => x < to ? Math.min(to, x + by) : Math.max(to, x - by)

/** What each word does, and what has to be true before it's done. With no `until`, it's done at once. */
const WORDS = {
  'light on': { act: house => { house.light.on = true } },
  'light off': { act: house => { house.light.on = false } },
  'tap open': { act: house => { house.tap.on = true } },
  'tap close': { act: house => { house.tap.on = false }, until: house => house.tap.open === 0 },
  'fridge open': { act: house => { house.fridge.on = true } },
  'fridge close': { act: house => { house.fridge.on = false }, until: house => house.fridge.open === 0 },
  'matchbox strike': { act: (house, { id }) => { house.matches.set(id, { at: 0, lit: 0, for: 0, out: false, taken: false }) } },
  'flame blow-out': { act: (house, { to }) => { house.match(to.id).out = true } },
  // Without a flame, it's only gas.
  'ring light': { act: (house, { taking }) => { house.ring.on = true; house.match(taking).taken = true } },
  'ring off': { act: house => { house.ring.on = false }, until: house => house.ring.flame === 0 && ![...house.matches.values()].some(match => match.taken) },
  'kettle fill': { act: house => { house.again.add('water') }, until: house => house.water === 1 },
  'soup warm': { act: house => { house.again.add('soup') }, until: house => house.soup === 1 },
  'milk find': { act: house => { house.again.add('milk') }, until: house => house.milk === 1 },
  sleep: { until: (house, { args }, since) => house.now - since >= Number(args[0]) / 1000 },
  print: { act: (house, { args }) => { house.printed.push(args.join('')) } },
}

export class House {
  now = 0
  power = 1
  light = { on: false, glow: 0 }
  tap = { on: false, open: 0 }
  fridge = { on: false, open: 0 }
  ring = { on: false, flame: 0 }
  /** By number. One that nobody takes burns on. */
  matches = new Map()
  water = 0
  soup = 0
  milk = 0
  /** Which of those have to be emptied out first, because somebody wants them done afresh. */
  again = new Set()
  printed = []
  /** What a hand has hold of. It can't shut while it's held. */
  held = new Set()
  #asked = new Map()
  #answers = []

  /** Someone says a word. The answer comes from `answers`, perhaps later. */
  tell(say) {
    const said = say.to ? `${say.to.kind} ${say.word}` : say.word
    const word = WORDS[said]
    if (!word) {
      this.#answers.push({ id: say.id, why: `There's nothing here to \`${said}\`.` })
      return
    }
    word.act?.(this, say)
    if (word.until) this.#asked.set(say.id, { until: word.until, say, since: this.now })
    else this.#answers.push({ id: say.id })
  }

  /** Nobody's waiting for `id` any more. */
  forget(id) {
    this.#asked.delete(id)
  }

  /** Is there anything in `answers`? */
  get answered() {
    return this.#answers.length > 0
  }

  /** What's been done since last time. */
  answers() {
    return this.#answers.splice(0)
  }

  /** It might have burnt out. */
  match(id) {
    return this.matches.get(id) ?? {}
  }

  /** A hand turns something the other way. It takes a match to light the ring. */
  turn(name) {
    if (name === 'fuse') this.power = 1 - this.power
    else if (this[name].on || name !== 'ring') this[name].on = !this[name].on
  }

  tick(dt) {
    this.now += dt
    const { light, tap, fridge, ring } = this
    if (this.power === 0) light.on = false
    light.glow = toward(light.glow, light.on ? 1 : 0, dt / (light.on ? 0.09 : 0.3))
    if (tap.on || !this.held.has('tap')) tap.open = toward(tap.open, tap.on ? 1 : 0, dt / (tap.on ? 0.35 : 0.9))
    if (fridge.on || !this.held.has('fridge')) fridge.open = toward(fridge.open, fridge.on ? 1 : 0, dt / (fridge.on ? 0.9 : 1.4))
    this.#matches(dt)
    if (ring.on || !this.held.has('ring')) ring.flame = toward(ring.flame, ring.on && ring.caught ? 1 : 0, dt / (ring.on ? 0.5 : 0.45))
    if (!ring.on) ring.caught = false

    const dark = light.glow === 0
    for (const name of this.again) {
      this[name] = toward(this[name], 0, dt / 0.25)
      if (this[name] === 0) this.again.delete(name)
    }
    this.water = within(this.water + dt * (tap.open / 8 - (dark && tap.open === 0 ? 1 / 3 : 0)))
    this.soup = within(this.soup + dt * (ring.flame / 11 - (dark && ring.flame === 0 ? 1 / 4 : 0)))
    this.milk = within(this.milk + dt * (fridge.open === 1 ? 1 / 4 : fridge.open === 0 && dark ? -1 : 0))

    for (const [id, { until, say, since }] of this.#asked) {
      if (until(this, say, since)) {
        this.#asked.delete(id)
        this.#answers.push({ id })
      }
    }
  }

  #matches(dt) {
    for (const [id, match] of this.matches) {
      if (match.taken && !this.ring.on) match.out = true
      match.lit = toward(match.lit, match.out ? 0 : 1, dt / 0.3)
      if (match.out && match.lit === 0) this.matches.delete(id)
      if (!match.taken || match.lit < 1) continue
      match.at = toward(match.at, 1, dt / 0.7)
      if (match.at === 1) {
        this.ring.caught = true
        match.out = true
      }
    }
  }

  /** Everything that's giving itself away, from 0 to 1. */
  shows() {
    return {
      light: this.light.glow * this.power,
      fridge: this.fridge.open * this.power,
      ring: this.ring.flame,
      match: Math.max(0, ...[...this.matches.values()].map(match => match.lit)),
      tap: this.tap.open,
    }
  }
}
