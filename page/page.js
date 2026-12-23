import { interpreter } from './interpreter.js'
import { House } from './house.js'
import { Visit } from './visit.js'
import { moments, ticks } from './moments.js'
import { Lit } from './text.js'
import { Pencil } from './pencil.js'
import { picture, names } from './picture.js'
import { hill } from './hill.js'
import { sound } from './sound.js'

const $ = id => document.getElementById(id)
const read = await interpreter(Uint8Array.from(atob($('wasm').textContent), letter => letter.charCodeAt(0)))
const root = document.documentElement
const noise = sound()

// The program

const KITCHEN = $('kitchen-later').textContent
const text = $('text')
const lit = new Lit($('lit'))
/** What the text says now. */
let program
const pencil = new Pencil($('strikes'), words => {
  noise.click(false)
  seen.struck = true
  change(words)
})

let sweeping
/** The program's different now. One that's running is asked to stop, and tidies up. */
function change(words, wait = 0) {
  retire()
  write(words)
  // On the hill, every house shows what that would do.
  clearTimeout(sweeping)
  sweeping = setTimeout(() => { if (goingOut && program.reads) sweep(0.1) }, wait)
}

function write(words) {
  if (text.value !== words) text.value = words
  program = read(words)
  next = null
  root.classList.remove('refused')
  lit.set(words)
  lit.blame(program.faults)
  pencil.set(words)
  tell(program.faults[0]?.message)
  $('anyway').hidden = !program.reads || program.faults.length === 0
  $('back').hidden = words === KITCHEN
}

function tell(message) {
  $('wrong').replaceChildren(...(message ?? '').split('`').map((part, at) => {
    if (at % 2 === 0) return part
    const code = document.createElement('code')
    code.textContent = part
    return code
  }))
}

text.addEventListener('focus', () => root.toggleAttribute('data-read', true))
text.addEventListener('input', () => {
  // Phones like to curl a quote.
  const { value, selectionStart, selectionEnd } = text
  if (/[“”]/.test(value)) {
    text.value = value.replace(/[“”]/g, '"')
    text.setSelectionRange(selectionStart, selectionEnd)
  }
  change(text.value, 400)
})
$('back').addEventListener('click', () => change(KITCHEN))

// The kitchen

let house = new House()
/** Will it go back to the hill by itself? */
let returning = false
/** The program in the house, while there is one. */
let visit = null
/** When to stop it, if this is a moment from the hill. */
let stopAt = null
const seen = { stops: 0, held: false, struck: false, hills: new Set() }

const lever = $('switch')
function flick(on) {
  if (lever.getAttribute('aria-checked') === String(on)) return
  lever.setAttribute('aria-checked', on)
  noise.click(on)
}
/** It rocks, and comes back. */
function refuse() {
  noise.click(true)
  noise.click(false, 0.13)
  root.classList.remove('refused')
  void root.offsetWidth
  root.classList.add('refused')
}

/** `later` wouldn't run it with a fault in it, so then it isn't `later` that does. */
function enter() {
  lit.clear()
  visit = new Visit(program, house, event => lit.hear(event))
  root.toggleAttribute('data-running', true)
  root.toggleAttribute('data-not-later', program.faults.length > 0)
}

function begin() {
  if (goingOut) house = new House()
  goingOut = false
  stopAt = null
  enter()
  flick(true)
}

function gone() {
  visit = null
  root.toggleAttribute('data-running', false)
  root.toggleAttribute('data-not-later', false)
}

function stop() {
  visit.stop()
  flick(false)
}

/** The program's asked to stop, and nobody's watching where it is any more. */
function retire() {
  if (!visit) return
  visit.stop()
  visit.hear = () => {}
  lit.clear()
  flick(false)
}

/** The power goes. The program's gone, and whatever it left is as it left it. */
function kill() {
  visit?.kill()
  gone()
  lit.clear()
  flick(false)
}

// A finger that's holding the tap keeps another's `click` from coming, so this goes by the touch itself.
lever.addEventListener('pointerdown', event => { if (event.button === 0) press() })
lever.addEventListener('click', event => {
  noise.wake()
  if (event.detail === 0) press()
})
function press() {
  noise.wake()
  if (visit && out < 0.5) {
    if (visit.stopped) refuse()
    stop()
  } else if (powerless()) {
    refuse()
  } else if (program.faults.length > 0) {
    refuse()
    // Going out at once shows that it was this press that did it.
    if (program.reads) goOut(1.2)
  } else {
    begin()
  }
}
$('anyway').addEventListener('click', () => {
  noise.wake()
  if (!powerless()) begin()
})
function powerless() {
  if (goingOut || house.power === 1) return false
  hint = { name: 'fuse', until: clock + 2.4 }
  return true
}
document.addEventListener('keydown', event => {
  if (event.key !== ' ' || event.target.closest?.('textarea, button')) return
  event.preventDefault()
  if (!event.repeat) press()
})

// The hill

/** One house for each moment, once they've been built. */
let others = []
/** The next lot, built and not begun. */
let next = null
/** How long they've been going, in the hill's seconds. */
let swept = 0
const SPEED = 3.5
/** Which of them is this one. */
let mine = 0
/** Where the camera's going, how far out it is, and how long the whole way takes. */
let goingOut = false
let out = 0
let way = 3

/** Every house starts again, with the program as it is now, in `wait` seconds. */
function sweep(wait) {
  others = next ?? moments(program)
  next = null
  const stopped = house.stoppedAt ?? 0
  mine = others.reduce((near, one, at) => Math.abs(one.at - stopped) < Math.abs(others[near].at - stopped) ? at : near, 0)
  others.forEach((one, at) => { one.wait = at / others.length * 0.7 })
  swept = -wait
}

function goOut(seconds = 3) {
  retire()
  sweep(goingOut ? 0.1 : seconds * 0.7)
  way = seconds
  goingOut = true
  seen.hills.add(text.value)
  $('away').hidden = false
}

/** Goes into one of the houses, a little before it's stopped. */
function goIn(at) {
  const run = others[at]
  mine = at
  house = new House()
  enter()
  while (!visit.end && house.now < run.at - 1.6) visit.tick(1 / 60)
  house.answers()
  flick(true)
  stopAt = run.at
  goingOut = false
  returning = true
}

$('away').addEventListener('click', () => {
  noise.wake()
  if (goingOut) goingOut = false
  else goOut()
})
$('mute').addEventListener('click', () => {
  noise.wake()
  noise.muted = !noise.muted
  $('mute').setAttribute('aria-pressed', noise.muted)
})

// Hands

const stage = $('stage')
const image = async name => {
  const element = new Image()
  element.src = IMAGES[name]
  await element.decode()
  return createImageBitmap(element, { colorSpaceConversion: 'none', premultiplyAlpha: 'none' })
}
const images = Object.fromEntries(await Promise.all(names.map(async name => [name, await image(name)])))
const { draw, places } = await picture($('kitchen'), images)
const hillside = hill($('hill'))

/** From the stage to the picture, which loses its edges when the stage is another shape. */
function crop() {
  const shape = stage.clientWidth / stage.clientHeight / (10 / 9)
  return [Math.min(1, shape), Math.min(1, 1 / shape)]
}
function under(x, y) {
  const [wide, high] = crop()
  const px = 0.5 + (x - 0.5) * wide, py = 0.5 + (y - 0.5) * high
  // A thumb is wider than a tap.
  const thumb = 22 / stage.clientWidth * wide
  const at = ['tap', 'ring', 'hob', 'fuse', 'fridge'].find(name => {
    const [x0, y0, x1, y1] = places[name]
    return px > x0 - thumb && px < x1 + thumb && py > y0 - thumb && py < y1 + thumb
  })
  return at === 'hob' ? 'ring' : at
}

const hands = new Map()
stage.addEventListener('pointerdown', event => {
  if (event.target.closest('button')) return
  noise.wake()
  const box = stage.getBoundingClientRect()
  const x = (event.clientX - box.left) / box.width, y = (event.clientY - box.top) / box.height
  if (out > 0.5) {
    const at = goingOut ? hillside.at(x, y, others.length) : -1
    if (at >= 0) goIn(at)
    return
  }
  const name = under(x, y)
  if (!name) return
  stage.setPointerCapture(event.pointerId)
  hands.set(event.pointerId, { name, since: event.timeStamp })
  house.held.add(name)
})
for (const kind of ['pointerup', 'pointercancel']) {
  stage.addEventListener(kind, event => {
    const hand = hands.get(event.pointerId)
    if (!hand) return
    hands.delete(event.pointerId)
    house.held.delete(hand.name)
    if (kind === 'pointercancel') return
    if (event.timeStamp - hand.since > 300) {
      seen.held = true
      return
    }
    house.turn(hand.name)
    if (house.power === 0) kill()
  })
}

// Time

/** Where to look, for someone who might want to know. */
let hint = null
let clock = 0
let last
let frames = 0
/** How long it's been since anything happened, and when to show that a line can be struck out. */
let calm = 0
let trace = 0
for (const kind of ['pointerdown', 'pointermove', 'keydown', 'input']) {
  document.addEventListener(kind, () => {
    calm = 0
    if (kind !== 'pointermove') returning = false
  }, { capture: true })
}

function live(dt) {
  if (!visit) {
    house.tick(dt)
    return
  }
  if (stopAt !== null && house.now >= stopAt && !visit.stopped) stop()
  try {
    visit.tick(dt)
  } catch (error) {
    // The interpreter's broken. The house isn't, and it stays as it was left.
    console.error(error)
    gone()
    tell(`The interpreter broke: ${error.message}`)
  }
  if (!visit?.end) return
  const { end, stopped } = visit
  const old = visit.program !== program
  gone()
  if (old) return
  root.toggleAttribute('data-read', true)
  flick(false)
  if (end.how === 'failed') {
    tell(end.message)
    lit.blame([end])
  } else if (stopped && stopAt === null) {
    seen.stops++
    if (!seen.hills.has(text.value)) {
      // It takes a moment to build, so that happens while it's dark.
      setTimeout(() => {
        next = moments(program)
        hillside.spot(0, next.length)
      }, 500)
      setTimeout(() => { if (!visit && !goingOut) goOut() }, 1300)
    }
  }
}

const ease = t => t * t * (3 - 2 * t)

function frame(time) {
  const dt = Math.min(0.05, (time - (last ?? time)) / 1000)
  last = time
  clock += dt

  if (visit && !visit.stopped) house.stoppedAt = house.now
  live(dt)
  out = Math.min(1, Math.max(0, out + (goingOut ? dt / way : -dt / 1.4)))
  if (out > 0) {
    swept += dt
    for (const [at, one] of others.entries()) {
      const from = Math.max(0, (swept - dt - one.wait) * SPEED), to = Math.max(0, (swept - one.wait) * SPEED)
      const lamp = one.house.light.glow
      for (let i = ticks(from, to); i > 0; i--) one.tick()
      if (lamp > 0 && one.house.light.glow === 0) noise.out(hillside.spot(at, others.length)[0] * 2 - 1)
    }
  }
  noise.hear(house, { dt, hill: ease(out), others: others.map(one => one.house) })

  const light = (house.light.glow * house.power * (1 - ease(out))).toFixed(2)
  if (light !== root.style.getPropertyValue('--light')) root.style.setProperty('--light', light)
  $('hill').hidden = out === 0
  rest(dt)
  point()
  const printed = house.printed.slice(-4).join('\n')
  if (printed !== $('printed').textContent) $('printed').textContent = printed
  requestAnimationFrame(frame)

  // Nobody minds if a still night flickers less.
  if (calm > 8 && frames++ % 5 > 0 && !leaves()) return
  // Further out than this, the picture's lost in the window's own glow.
  if (ease(out) < 0.36) {
    draw({
      light: house.light.glow, fridge: house.fridge.open, power: house.power, fuse: house.power, tap: house.tap.open,
      water: house.water, ring: house.ring.flame, soup: house.soup, match: house.matches.values().next().value ?? null, milk: house.milk, now: clock,
    })
  }
  if (out > 0) hillside.draw({ houses: others.map((one, at) => (at === mine && !goingOut ? house : one.house).shows()), mine, out: ease(out), now: clock, inside: $('kitchen') })
}

/** Is anything on, here or on the hill? */
const leaves = () => [house, ...goingOut ? others.map(one => one.house) : []].some(house => Object.values(house.shows()).some(shown => shown > 0))

/** What happens when nothing does. */
function rest(dt) {
  const still = !visit && (out === 0 || goingOut && swept > others.at(-1).at / SPEED + 1.5)
  calm = still ? calm + dt : 0
  if (calm === 0) trace = 1.2
  if (returning && calm > (leaves() ? 2.6 : 1.2)) {
    returning = false
    goingOut = true
  }
  if (calm > trace && !returning && !seen.struck && seen.hills.size > 0 && program.faults.length === 0) {
    pencil.trace()
    trace += 5
  }
}

/** Breathes on whatever's worth touching next. */
function point() {
  const now = hint && clock < hint.until ? hint.name : seen.stops > 1 && !seen.held && house.tap.open === 1 && out === 0 ? 'tap' : null
  $('hint').hidden = !now
  if (!now) return
  const [x0, y0, x1, y1] = places[now]
  const [wide, high] = crop()
  $('hint').style.left = `${(((x0 + x1) / 2 - 0.5) / wide + 0.5) * 100}%`
  $('hint').style.top = `${(((y0 + y1) / 2 - 0.5) / high + 0.5) * 100}%`
}

for (const canvas of [$('kitchen'), $('hill')]) {
  // A phone takes the pictures away when it needs the room.
  canvas.addEventListener('webglcontextlost', () => location.reload())
}
write(KITCHEN)
requestAnimationFrame(frame)
root.toggleAttribute('data-ready', true)
// It might have been pressed before all of this was here.
if (lever.getAttribute('aria-checked') === 'true') begin()
