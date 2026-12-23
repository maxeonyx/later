// The page's own program in the page's own house, run by the interpreter as the page has it. Build first: node page/build.js
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { interpreter } from './interpreter.js'
import { House } from './house.js'
import { Visit } from './visit.js'
import { strikes } from './strike.js'

const here = path => readFileSync(new URL(path, import.meta.url))
const read = await interpreter(here('../target/wasm32-unknown-unknown/release/later.wasm'))
const kitchen = here('./kitchen.later').toString()

const FRAME = 1 / 60
const dark = { light: 0, fridge: 0, ring: 0, match: 0, tap: 0 }

/** Someone in a house of their own, who goes on until `until` says so. */
function visiting(text) {
  const house = new House()
  const heard = []
  const tell = house.tell.bind(house)
  house.tell = say => { heard.push(say.to ? `${say.to.kind} ${say.word}` : say.word); tell(say) }
  const visit = new Visit(read(text), house)
  const go = until => {
    for (let frames = 0; frames < 60 * 60; frames++) {
      if (until()) return
      visit.tick(FRAME)
    }
    assert.fail('It went on for a minute')
  }
  const wait = seconds => { const from = house.now; go(() => house.now >= from + seconds) }
  return { house, heard, visit, go, wait }
}

test('the kitchen is dark afterwards, whenever it is stopped, and the light is last', () => {
  assert.deepEqual(read(kitchen).faults, [])
  const whole = visiting(kitchen)
  whole.go(() => whole.visit.end)
  for (let at = 0; at < whole.house.now; at += FRAME) {
    const { house, heard, visit, go, wait } = visiting(kitchen)
    go(() => house.now >= at)
    visit.stop()
    go(() => visit.end)
    assert.equal(heard.at(-1), 'light off', `stopped at ${at}`)
    const { light, ...others } = house.shows()
    assert.deepEqual(others, { fridge: 0, ring: 0, match: 0, tap: 0 }, `stopped at ${at}`)
    wait(1)
    assert.deepEqual(house.shows(), dark, `stopped at ${at}`)
  }
})

test('without one of its promises it is refused, and what it forgot stays on', () => {
  const left = ['light', 'tap', 'ring', 'fridge']
  const all = strikes(kitchen).filter(strike => strike.promise)
  assert.equal(all.length, left.length)
  all.forEach(({ at, text }, which) => {
    assert.equal(read(text).faults.length, 1)
    const { house, visit, go, wait } = visiting(text)
    wait(3)
    visit.stop()
    go(() => visit.end)
    wait(3)
    assert.deepEqual(house.shows(), { ...dark, [left[which]]: 1 })
  })
})

test('anything can be struck out and put back, and the house takes whatever is left', () => {
  const all = strikes(kitchen)
  assert.equal(all.length, kitchen.split('\n').filter(line => /\w/.test(line)).length)
  for (const { at, text } of all) {
    assert.equal(strikes(text).find(strike => strike.at === at).text, kitchen)
    if (!read(text).reads) continue
    const { visit, go, wait } = visiting(text)
    // The kettle never fills if nobody opened the tap.
    wait(3)
    visit.stop()
    go(() => visit.end)
    assert.notEqual(visit.end.how, 'failed', `without line ${at + 1}`)
  }
})

test('a match that is used twice is only a match that has gone out', () => {
  const { house, visit, go } = visiting('let flame = matchbox strike\ndefer { flame blow-out }\nring light(flame)\ndefer { ring off await }\nsoup warm await')
  go(() => visit.end)
  assert.equal(visit.end.how, 'done')
  assert.equal(house.shows().ring, 0)
})

test('after a power cut, the jobs are done again', () => {
  const { house, visit, wait } = visiting(kitchen)
  wait(4)
  house.turn('fuse')
  visit.kill()
  wait(20)
  house.turn('fuse')
  const again = new Visit(read(kitchen), house)
  let took = 0
  for (; !again.end; took += 1 / 60) again.tick(1 / 60)
  assert.ok(took > 8, `it took ${took} s`)
  for (let t = 0; t < 1; t += 1 / 60) house.tick(1 / 60)
  assert.deepEqual(house.shows(), dark)
})

test('the light waits for as long as someone holds the tap', () => {
  const { house, visit, go, wait } = visiting(kitchen)
  wait(2)
  house.held.add('tap')
  visit.stop()
  wait(20)
  assert.equal(visit.end, null)
  assert.deepEqual(house.shows(), { ...dark, light: 1, tap: 1 })
  house.held.delete('tap')
  go(() => visit.end)
  wait(1)
  assert.deepEqual(house.shows(), dark)
})

test('when the power goes, the light dies and the gas and the tap do not', () => {
  const { house, visit, wait } = visiting(kitchen)
  wait(3)
  house.turn('fuse')
  visit.kill()
  wait(20)
  assert.deepEqual(house.shows(), { ...dark, ring: 1, tap: 1 })
})
