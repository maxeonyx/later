// What you hear. It listens to the house, never to the program, so whatever's left on goes on sounding.

/**
 * Works out every sound, a little at a time, and gives back a function that puts them together in an AudioContext, which is quick.
 * It's apart from `sound` so that a run can be recorded as well as played.
 */
export async function soundscape() {
  const RATE = 24000 // Nothing here is higher than half of it.
  const OUT = 48000 // What `context` has to run at.
  const clamp = x => Math.min(1, Math.max(0, x))
  const mix = (a, b, t) => a + (b - a) * t
  const between = (a, b) => mix(a, b, Math.random())
  const hiss = () => Math.random() * 2 - 1

  /** A sound worked out once, sample by sample, with its loudest at 1. */
  function make(seconds, wave, rate = RATE) {
    const buffer = new AudioBuffer({ length: Math.round(seconds * rate), sampleRate: rate })
    const samples = buffer.getChannelData(0)
    let loudest = 0
    for (let i = 0; i < samples.length; i++) {
      samples[i] = wave(i / rate)
      loudest = Math.max(loudest, Math.abs(samples[i]))
    }
    for (let i = 0; i < samples.length; i++) samples[i] /= loudest
    return buffer
  }
  /** Takes the edge off what goes through it. The cutoff can move. */
  function soft(rate = RATE) {
    let y = 0, was, part
    return (x, cutoff) => {
      if (cutoff !== was) part = 1 - Math.exp(-2 * Math.PI * (was = cutoff) / rate)
      return y += part * (x - y)
    }
  }
  /** Something struck at `from`: each part of its ring has a pitch, a loudness and how long it lasts. */
  const struck = (from, parts) => t => {
    const since = t - from
    if (since < 0) return 0
    return Math.min(1, since / 0.0004) * parts.reduce((sum, [pitch, loud, lasts]) => sum + loud * Math.sin(2 * Math.PI * pitch * since) * Math.exp(-since / lasts), 0)
  }
  /** The scrape in a knock, over in a few thousandths of a second. */
  const scrape = (from, loud, lasts) => t => t < from ? 0 : loud * hiss() * Math.exp(-(t - from) / lasts)
  const together = (...waves) => t => waves.reduce((sum, wave) => sum + wave(t), 0)
  const swell = (t, rise, fall) => t < 0 ? 0 : Math.min(1, t / rise) * Math.exp(-Math.max(0, t - rise) / fall)

  /** Writes little sounds round and round a loop, so it has no seam. */
  function scatter(seconds, sounds) {
    const samples = new Float32Array(Math.round(seconds * RATE))
    for (const { from, lasts, wave } of sounds) {
      for (let i = 0; i < lasts * RATE; i++) samples[(Math.round(from * RATE) + i) % samples.length] += wave(i / RATE)
    }
    let i = 0
    return make(seconds, () => samples[i++])
  }

  /** Where a sound happens: every reflection of a room, or of a valley. */
  function echo(seconds, bright) {
    const buffer = new AudioBuffer({ length: seconds * OUT, sampleRate: OUT, numberOfChannels: 2 })
    for (const channel of [0, 1]) {
      const samples = buffer.getChannelData(channel), dull = soft(OUT)
      let cutoff, loud
      for (let i = 0; i < samples.length; i++) {
        if (i % 64 === 0) {
          const t = i / samples.length
          cutoff = bright * Math.exp(-2.2 * t)
          loud = Math.min(1, t * 60) * (1 - t) * Math.exp(-5.5 * t)
        }
        samples[i] = loud * dull(hiss(), cutoff)
      }
    }
    return buffer
  }

  /** Each cricket keeps its own time, and comes round a whole number of times. */
  const crickets = (seconds, each) => scatter(seconds, each.flatMap(({ pitch, chirps, pulses, loud }) => {
    const start = between(0, seconds)
    return Array.from({ length: chirps * pulses }, (_, i) => ({
      from: start + Math.floor(i / pulses) * seconds / chirps + (i % pulses) * 0.029,
      lasts: 0.02,
      wave: t => loud * (0.6 + 0.4 * (i % pulses) / pulses) * Math.sin(2 * Math.PI * pitch * t) * Math.sin(Math.PI * t / 0.02) ** 2,
    }))
  }))

  const WORK = {
    noise: () => make(3.1, hiss),
    // The unsteadiness in things: slow and random, either side of 0. Its ends meet.
    unsteady: () => {
      const waves = Array.from({ length: 16 }, (_, i) => ({ turns: 3 + 3 * i, at: between(0, 7) }))
      return make(0.8, t => waves.reduce((sum, wave) => sum + Math.sin(2 * Math.PI * wave.turns * t / 0.8 + wave.at), 0), 8000)
    },
    room: () => echo(0.32, 5200),
    valley: () => echo(2.4, 3800),
    on: () => make(0.16, together(
      struck(0, [[2450, 0.2, 0.004], [3900, 0.12, 0.003]]), scrape(0, 0.16, 0.0012),
      struck(0.023, [[165, 0.75, 0.024], [640, 0.5, 0.013], [1380, 0.42, 0.008], [2950, 0.2, 0.005]]), scrape(0.023, 0.4, 0.0018))),
    off: () => make(0.18, together(
      struck(0, [[128, 0.85, 0.03], [505, 0.55, 0.016], [1090, 0.36, 0.009], [2300, 0.14, 0.005]]), scrape(0, 0.32, 0.002),
      struck(0.016, [[1900, 0.14, 0.004], [3300, 0.07, 0.003]]))),
    knob: () => make(0.05, together(struck(0, [[1700, 0.6, 0.004], [820, 0.5, 0.006]]), scrape(0, 0.3, 0.001))),
    pop: () => make(0.12, together(struck(0, [[190, 1, 0.018], [92, 0.6, 0.03]]), scrape(0, 0.18, 0.004))),
    // The door's weight, then the bottles in it.
    shut: () => {
      const rubber = soft()
      const thump = struck(0.012, [[72, 1, 0.075], [118, 0.6, 0.05], [196, 0.22, 0.03]])
      const bottles = together(struck(0.034, [[2310, 0.05, 0.05], [3480, 0.03, 0.03]]), struck(0.081, [[2740, 0.035, 0.05], [4120, 0.016, 0.03]]), struck(0.117, [[2310, 0.016, 0.04]]))
      return make(0.5, t => thump(t) + rubber(hiss(), 420) * 2.6 * swell(t, 0.014, 0.03) + bottles(t))
    },
    unseal: () => {
      const rubber = soft()
      const bottles = together(struck(0.1, [[2740, 0.1, 0.05], [4120, 0.05, 0.03]]), struck(0.16, [[2310, 0.07, 0.05]]))
      return make(0.4, t => rubber(hiss(), 260 + 2600 * clamp(t / 0.07)) * swell(t, 0.05, 0.022) + struck(0.045, [[104, 0.35, 0.03]])(t) + bottles(t))
    },
    strike: () => {
      const head = soft(), tip = soft(), body = soft()
      let grit = 0
      return make(1.1, t => {
        if (Math.random() < 0.012) grit = between(0.2, 1)
        const x = tip(hiss(), 5500), scratch = x - head(x, 1900)
        const flare = body(hiss(), 500 + 2600 * Math.exp(-Math.max(0, t - 0.13) / 0.09))
        return scratch * grit * 0.5 * (t < 0.13 ? 0.4 + t / 0.2 : Math.exp(-(t - 0.13) / 0.012)) + flare * 1.5 * swell(t - 0.1, 0.05, 0.2)
      })
    },
    catches: () => {
      const breath = soft(), again = soft()
      return make(0.8, t => {
        const cutoff = 140 + 900 * swell(t, 0.06, 0.09)
        return again(breath(hiss(), cutoff), cutoff) * 5 * swell(t, 0.045, 0.1) + 0.5 * Math.sin(2 * Math.PI * (52 * t + 1.9 * (1 - Math.exp(-t / 0.05)))) * swell(t, 0.03, 0.09)
      })
    },
    drip: () => make(0.14, t => Math.sin(2 * Math.PI * (620 * t + 2600 * t * t)) * swell(t, 0.002, 0.021)),
    // Two notes, the second lower, from the other side of the valley.
    ruru: () => {
      const breath = soft()
      let turn = 0
      const hoot = (t, from, lasts) => Math.sin(Math.PI * clamp((t - from) / lasts)) ** 0.7
      return make(0.95, t => {
        const second = t > 0.36
        turn += (second ? mix(806, 778, clamp((t - 0.36) / 0.5)) : mix(862, 884, clamp(t / 0.2))) / RATE
        const loud = second ? hoot(t, 0.38, 0.5) : 0.8 * hoot(t, 0, 0.27)
        return loud * (Math.sin(2 * Math.PI * turn) + 0.09 * Math.sin(4 * Math.PI * turn) + 0.03 * Math.sin(6 * Math.PI * turn) + 0.12 * breath(hiss(), 900))
      })
    },
    // One small house. Its pitch is G, and the others are found by playing it slower or faster.
    house: () => make(1.6, t => Math.min(1, t / 0.005) * (Math.sin(2 * Math.PI * 784 * t) * Math.exp(-t / 0.26) + 0.22 * Math.sin(2 * Math.PI * 1568 * t) * Math.exp(-t / 0.09) + 0.05 * Math.sin(2 * Math.PI * 3140 * t) * Math.exp(-t / 0.03))),
    simmer: () => scatter(5.3, Array.from({ length: 120 }, () => {
      const pitch = between(150, 430), loud = Math.random() ** 2, lasts = between(0.012, 0.035)
      return { from: between(0, 5.3), lasts: 0.12, wave: t => loud * Math.sin(2 * Math.PI * (pitch * t + pitch * 5 * t * t)) * swell(t, 0.004, lasts) }
    })),
    near: () => crickets(7.3, [{ pitch: 4380, chirps: 13, pulses: 3, loud: 1 }, { pitch: 4710, chirps: 9, pulses: 4, loud: 0.3 }]),
    far: () => crickets(5.9, [{ pitch: 4550, chirps: 8, pulses: 3, loud: 0.6 }, { pitch: 5040, chirps: 13, pulses: 2, loud: 0.22 }]),
  }
  const made = {}
  for (const [name, work] of Object.entries(WORK)) {
    made[name] = work()
    await new Promise(rested => setTimeout(rested))
  }

  return function within(context) {
    function node(it, to, settings = {}) {
      for (const [name, value] of Object.entries(settings)) it[name] instanceof AudioParam ? it[name].value = value : it[name] = value
      if (to) it.connect(to)
      return it
    }
    const gain = (to, value = 0) => node(context.createGain(), to, { gain: value })
    const filter = (to, type, frequency, Q = 0.7) => node(context.createBiquadFilter(), to, { type, frequency, Q })
    const side = (to, pan) => node(context.createStereoPanner(), to, { pan })
    function loop(buffer, rate, ...to) {
      const source = node(context.createBufferSource(), null, { buffer, loop: true, playbackRate: rate })
      for (const each of to) source.connect(each)
      source.start(0, Math.random() * buffer.duration)
    }
    function play(buffer, to, { loud = 1, rate = 1, after = 0 } = {}) {
      const source = node(context.createBufferSource(), gain(to, loud), { buffer, playbackRate: rate })
      source.start(context.currentTime + after)
    }
    /** Moves something smoothly, and only bothers it when there's something to say. */
    function moves(param) {
      let sent = param.value
      return (value, seconds) => {
        if (value === sent || (value !== 0 && Math.abs(value - sent) < 0.01 * Math.abs(sent))) return
        sent = value
        param.setTargetAtTime(value, context.currentTime, seconds)
      }
    }

    const all = node(context.createDynamicsCompressor(), null, { threshold: -20, knee: 18, ratio: 3, attack: 0.004, release: 0.22 })
    const kitchen = gain(all, 1), outside = filter(all, 'lowpass', 3200)
    const room = gain(node(context.createConvolver(), kitchen, { buffer: made.room }), 0.5)
    const valley = gain(node(context.createConvolver(), outside, { buffer: made.valley }), 0.9)
    const spot = pan => { const at = side(kitchen, pan); at.connect(room); return at }
    const at = { switch: spot(0.3), tap: spot(0.08), fridge: spot(-0.45), ring: spot(0.45) }

    // The tap: its jet, the empty kettle ringing, and the air left in it, which sings higher as there's less.
    const stream = gain(at.tap, 1)
    const jet = gain(stream), empty = gain(stream), sings = gain(stream)
    const air = filter(sings, 'bandpass', 430, 4), overtone = filter(gain(sings, 0.5), 'bandpass', 1290, 6)
    loop(made.unsteady, 0.35, gain(stream.gain, 0.34))

    const jets = gain(at.ring), roar = gain(at.ring), soup = gain(filter(at.ring, 'lowpass', 900))
    const match = gain(at.ring), flicker = gain(match, 0.6)
    loop(made.unsteady, 0.25, gain(flicker.gain, 0.4))
    loop(made.simmer, 1, soup)

    loop(made.noise, 1,
      filter(filter(jet, 'lowpass', 5200), 'highpass', 1500), filter(empty, 'bandpass', 1130, 16), air, overtone,
      filter(filter(jets, 'lowpass', 4800), 'highpass', 900), filter(roar, 'bandpass', 210, 0.8), filter(flicker, 'bandpass', 620, 0.6))

    // Fifty times a second, as it is here.
    const hum = gain(at.fridge), casing = filter(hum, 'lowpass', 320)
    const motor = node(context.createOscillator(), casing, { frequency: 50 })
    const parts = new Float32Array([0, 0.12, 0.7, 0.25, 0.6, 0.15, 0.55, 0.1, 0.42, 0.05, 0.3, 0, 0.22, 0, 0.15])
    motor.setPeriodicWave(context.createPeriodicWave(new Float32Array(parts.length), parts))
    motor.start()

    const night = gain(outside), wind = gain(filter(night, 'lowpass', 520), 0.09)
    night.connect(gain(valley, 0.25))
    loop(made.near, 1, side(gain(night, 0.105), -0.6))
    loop(made.far, 1, side(gain(night, 0.09), 0.55))
    loop(made.noise, 0.9, filter(wind, 'bandpass', 260, 0.6))
    loop(made.unsteady, 0.012, gain(wind.gain, 0.08))

    const move = {
      kitchen: moves(kitchen.gain), night: moves(night.gain), outside: moves(outside.frequency),
      jet: moves(jet.gain), empty: moves(empty.gain), sings: moves(sings.gain), air: moves(air.frequency), overtone: moves(overtone.frequency),
      jets: moves(jets.gain), roar: moves(roar.gain), match: moves(match.gain), soup: moves(soup.gain),
      hum: moves(hum.gain), casing: moves(casing.frequency), motor: moves(motor.detune),
    }

    /** The house as it was last heard. Nobody's heard it yet, and it's at rest. */
    let was = { power: 1, flow: 0, knob: false, flame: 0, door: 0, matches: new Set() }
    let owl = null
    /** How many houses have just gone out, forgetting as time passes. */
    let crowd = 0, since = 0, last

    return {
      to: all,

      click(on) {
        play(on ? made.on : made.off, at.switch, { loud: on ? 0.3 : 0.36, rate: between(0.97, 1.03) })
      },

      out(pan) {
        const now = context.currentTime
        crowd = crowd * Math.exp((since - now) / 0.4) + 1
        since = now
        // G, A, B, D and E, and never the same one twice running.
        const steps = [-10, -8, -5, -3, 0, 2, 4, 7, 9].filter(step => step !== last)
        last = steps[Math.floor(Math.random() * steps.length)]
        const where = side(outside, clamp(pan * 0.5 + 0.5) * 1.6 - 0.8)
        where.connect(valley)
        play(made.house, where, { loud: between(0.03, 0.065) / Math.sqrt(1 + crowd / 4), rate: 2 ** (last / 12), after: between(0, 0.05) })
      },

      hear(house, { dt, hill }) {
        const { power, water, soup, tap: { open: flow }, ring: { on: knob, caught, flame }, fridge: { open: door } } = house
        const lit = house.light.glow * power, dark = 1 - lit
        const is = { power, flow, knob, flame, door, matches: new Set(house.matches.keys()) }

        if (is.power !== was.power) play(is.power ? made.on : made.off, at.fridge, { loud: 0.24, rate: 0.62 })
        if (is.door > 0 && was.door === 0) play(made.unseal, at.fridge, { loud: 0.09 })
        if (is.door === 0 && was.door > 0) play(made.shut, at.fridge, { loud: 0.26 })
        if (is.knob !== was.knob) play(made.knob, at.ring, { loud: 0.05 })
        if (is.flame > 0 && was.flame === 0) play(made.catches, at.ring, { loud: 0.24 })
        if (is.flame === 0 && was.flame > 0) play(made.pop, at.ring, { loud: 0.09 })
        for (const id of is.matches) if (!was.matches.has(id)) play(made.strike, at.ring, { loud: 0.24 })
        // The last of the water comes in drops.
        const plink = after => play(made.drip, at.tap, { loud: between(0.03, 0.06), rate: between(0.85, 1.1) * mix(0.8, 1.3, water), after })
        if (flow > 0 && flow < 0.3 && flow < was.flow && Math.random() < dt * 12) plink(0)
        if (flow === 0 && was.flow > 0) [0.18, 0.52, 1.35].forEach(plink)
        was = is

        const pitch = 343 / 4 / mix(0.2, 0.052, water) * mix(0.72, 1, flow)
        move.jet(0.03 * flow ** 1.4, 0.04)
        move.sings(0.32 * flow ** 0.8 * mix(1, 0.62, water), 0.04)
        move.empty(0.32 * flow * Math.max(0, 1 - water * 5) ** 2, 0.06)
        move.air(pitch, 0.05)
        move.overtone(pitch * 2.9, 0.05)

        // Gas that nothing has lit yet has no roar to it.
        move.jets(0.03 * (knob && !caught ? 0.65 : flame), 0.05)
        move.roar(0.16 * flame, 0.07)
        move.match(0.12 * Math.max(0, ...[...house.matches.values()].map(match => match.lit)), 0.05)
        move.soup(0.05 * clamp((soup - 0.25) / 0.6) * clamp(0.15 + flame), 0.3)

        // The motor runs down when its power goes. In a dark kitchen with the door shut, it rests.
        move.hum(0.1 * power * Math.max(0.55 * lit, door), power === 0 ? 0.07 : 0.5)
        move.casing(mix(320, 1100, door), 0.15)
        move.motor(power === 0 ? -1100 : 0, power === 0 ? 0.13 : 0.3)

        move.kitchen((1 - clamp(hill)) ** 2, 0.08)
        move.night(mix(mix(0.13, 0.42, dark), 0.7, hill), dark > 0 ? 0.9 : 0.35)
        move.outside(mix(3200, 5500, hill), 0.3)
        if (dark < 1) owl = null
        else {
          owl ??= between(3, 5)
          owl -= dt
          if (owl < 0) {
            owl = between(13, 28)
            const far = side(gain(night, 0.05), between(-0.7, 0.7))
            far.connect(gain(valley, 0.06))
            play(made.ruru, far, { rate: between(0.985, 1.015) })
          }
        }
      },
    }
  }
}

/** The page's sound. It's silent until a tap wakes it, and while nobody's looking. */
export function sound() {
  // Made before it's wanted, because it's slow to make and the first tap shouldn't wait for it.
  const context = window.AudioContext && new AudioContext({ sampleRate: 48000 })
  let heard, master
  let woken = false, muted = false
  const resting = () => !woken || document.hidden

  function settle() {
    if (!context) return
    master?.gain.setTargetAtTime(muted || resting() ? 0 : 1, context.currentTime, 0.012)
    // A phone can refuse to start outside a tap. The next tap asks again.
    if (!resting()) context.resume().catch(() => {})
    else setTimeout(() => { if (resting()) context.suspend().catch(() => {}) }, 80)
  }
  document.addEventListener('visibilitychange', settle)
  settle()

  if (context) soundscape().then(build => {
    master = context.createGain()
    master.gain.value = 0
    master.connect(context.destination)
    heard = build(context)
    heard.to.connect(master)
    settle()
  })

  return {
    /** Call it inside a tap: a phone only lets sound start there. */
    wake() {
      woken = true
      settle()
    },
    get muted() { return muted },
    set muted(value) {
      muted = value
      settle()
    },
    click(on) {
      if (!muted) heard?.click(on)
    },
    out(pan) {
      if (context?.state === 'running') heard?.out(pan)
    },
    /** Call it every frame. */
    hear(house, scene) {
      if (context?.state === 'running') heard?.hear(house, scene)
    },
  }
}
