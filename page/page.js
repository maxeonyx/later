import { interpreter } from './interpreter.js'
import { House } from './house.js'
import { Visit } from './visit.js'
import { Lit } from './text.js'
import { picture, names } from './picture.js'

const $ = id => document.getElementById(id)
const bytes = Uint8Array.from(atob($('wasm').textContent), letter => letter.charCodeAt(0))
const read = await interpreter(bytes)

const text = $('text')
const lit = new Lit($('lit'))
const house = new House()
/** The program in the house, while there is one. */
let visit = null

function write(program) {
  text.value = program
  lit.set(program)
}
write($('kitchen-later').textContent)
text.addEventListener('input', () => lit.set(text.value))

const lever = $('switch')
const flick = on => lever.setAttribute('aria-checked', on)
lever.addEventListener('click', () => {
  if (visit) {
    visit.stop()
    flick(false)
    return
  }
  const program = read(text.value)
  if (!program.reads || program.faults.length > 0) return
  lit.clear()
  visit = new Visit(program, house, event => lit.hear(event))
  flick(true)
})

const image = async name => {
  const element = new Image()
  element.src = IMAGES[name]
  await element.decode()
  return createImageBitmap(element, { colorSpaceConversion: 'none', premultiplyAlpha: 'none' })
}
const images = Object.fromEntries(await Promise.all(names.map(async name => [name, await image(name)])))
const stage = $('kitchen')
const { draw, places } = await picture(stage, images)

/** What's under a finger, if it's something a hand can move. */
function under({ clientX, clientY }) {
  const box = stage.getBoundingClientRect()
  const shape = box.width / box.height / (10 / 9)
  const x = 0.5 + ((clientX - box.left) / box.width - 0.5) * Math.min(1, shape)
  const y = 0.5 + ((clientY - box.top) / box.height - 0.5) * Math.min(1, 1 / shape)
  return ['tap', 'ring', 'fridge', 'fuse'].find(name => {
    const [x0, y0, x1, y1] = places[name]
    return x > x0 && x < x1 && y > y0 && y < y1
  })
}
const hands = new Map()
stage.addEventListener('pointerdown', event => {
  const name = under(event)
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
    if (kind === 'pointerup' && event.timeStamp - hand.since < 300) {
      house.turn(hand.name)
      if (house.power === 0 && visit) {
        visit.kill()
        lit.clear()
      }
    }
  })
}

let last
function frame(time) {
  const passed = Math.min(0.05, (time - (last ?? time)) / 1000)
  last = time
  if (visit) {
    visit.tick(passed)
    if (visit.end) {
      visit = null
      flick(false)
    }
  } else {
    house.tick(passed)
  }
  const match = house.matches.values().next().value ?? null
  document.documentElement.style.setProperty('--light', (house.light.glow * house.power).toFixed(3))
  draw({
    light: house.light.glow, fridge: house.fridge.open, power: house.power, fuse: house.power,
    tap: house.tap.open, water: house.water, ring: house.ring.flame, soup: house.soup, match, milk: house.milk, now: time / 1000,
  })
  requestAnimationFrame(frame)
}
requestAnimationFrame(frame)
