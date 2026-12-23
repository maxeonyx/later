// A hillside at night, with one small house for every moment the program could have been stopped.
// The hill and its houses are built once and painted once for each place the camera stands. Only the lights are drawn every frame.

// Numbers

const clamp = (x, low = 0, high = 1) => Math.min(high, Math.max(low, x))
const mix = (a, b, t) => a + (b - a) * t
const smooth = t => { t = clamp(t); return t * t * (3 - 2 * t) }

function dice(seed) {
  return (low = 0, high = 1) => {
    seed = (seed + 0x6d2b79f5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return low + (high - low) * (((t ^ (t >>> 14)) >>> 0) / 4294967296)
  }
}
const spot2 = (x, y) => { const n = Math.sin(x * 127.1 + y * 311.7) * 43758.5453; return n - Math.floor(n) }
/** Smooth, from -1 to 1. */
function noise(x, y) {
  const i = Math.floor(x), j = Math.floor(y), u = smooth(x - i), v = smooth(y - j)
  return mix(mix(spot2(i, j), spot2(i + 1, j), u), mix(spot2(i, j + 1), spot2(i + 1, j + 1), u), v) * 2 - 1
}

const add = (a, b, by = 1) => [a[0] + b[0] * by, a[1] + b[1] * by, a[2] + b[2] * by]
const sub = (a, b) => add(a, b, -1)
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
const long = a => Math.sqrt(dot(a, a))
const unit = a => { const l = long(a) || 1; return [a[0] / l, a[1] / l, a[2] / l] }

/** Column by column, as WebGL has it. */
function times(a, b) {
  const out = new Float32Array(16)
  for (let i = 0; i < 4; i++) for (let j = 0; j < 4; j++) for (let k = 0; k < 4; k++) out[i * 4 + j] += b[i * 4 + k] * a[k * 4 + j]
  return out
}
function looking(eye, at) {
  const back = unit(sub(eye, at)), right = unit(cross([0, 1, 0], back)), up = cross(back, right)
  const view = new Float32Array([right[0], up[0], back[0], 0, right[1], up[1], back[1], 0, right[2], up[2], back[2], 0, -dot(right, eye), -dot(up, eye), -dot(back, eye), 1])
  return { eye, right, up, back, view }
}
function seen(matrix, [x, y, z]) {
  const row = i => matrix[i] * x + matrix[4 + i] * y + matrix[8 + i] * z + matrix[12 + i]
  const w = row(3)
  return [row(0) / w * 0.5 + 0.5, 0.5 - row(1) / w * 0.5]
}

// The lie of the land. x goes right, y up, z towards you. The hill goes up in rows, about a house apart,
// each with a lane in front, a bank, and somewhere nearly flat to build.

const RUN = 11.5 // from one row to the next, along the ground
const SLOPE = 0.74
const GAP = 12.4 // from one house to the next
const TILT = 0.22 // how far down the camera looks
const EYE = 0.46 // how much it sees from top to bottom
const MOST = 128
const MOON = unit([-0.66, 0.6, -0.2])

/** How steep each part of a row is, from its lane to the next one's. */
const STEEP = [[-0.5, 0.04], [-0.31, 1.75], [-0.17, 0.42], [0.24, 2.0], [0.5, 0]]
const RISES = STEEP.slice(0, -1).map(([from, steep], i) => (STEEP[i + 1][0] - from) * steep)
const WHOLE = RISES.reduce((a, b) => a + b)

/** The height of the hill in rows, at `q` rows up it. */
function stepped(q) {
  const row = Math.round(q), at = q - row
  let up = -0.5
  for (let i = 0; i < RISES.length; i++) {
    const [from, steep] = STEEP[i], to = STEEP[i + 1][0]
    if (at < to || i === RISES.length - 1) return row + up + (at - from) * steep / WHOLE
    up += RISES[i] / WHOLE
  }
}

/** A hill as high as `high` metres seen from the front, which has its foot at the bottom of the picture. */
function land(high) {
  const wander = x => 3.6 * Math.sin(x / 21 + 1) + 1.6 * Math.sin(x / 9.3 + 4) + high * 0.1 * Math.sin(x / high * 3.6 + 0.5)
  const top = x => {
    const X = x / high
    return high * (0.6 + 0.045 * Math.sin(X * 3.1 + 0.9) + 0.02 * Math.sin(X * 8.3 + 2) - 0.13 * (X - 0.12) ** 2)
  }
  const back = (x, q) => wander(x) - q * RUN
  const rows = (x, z) => (wander(x) - z) / RUN
  const height = (x, q) => {
    const rough = stepped(q) * RUN * SLOPE + high * 0.022 * noise(x / 31, q / 2.3) + 1.1 * noise(x / 13, q / 1.4) + 0.25 * noise(x / 4, q * 3)
    const ridge = top(x) + noise(x / 7, 3) * 0.5
    const over = ridge - 0.3 * Math.max(0, rough - ridge), soft = 5
    const t = clamp(0.5 + 0.5 * (over - rough) / soft)
    return mix(over, rough, t) - soft * t * (1 - t)
  }
  return { high, top, back, rows, height, point: (x, q) => [x, height(x, q), back(x, q)], on: (x, z) => height(x, rows(x, z)) }
}

// Everything's made of triangles, each with what it's painted as

const PAINTS = { ground: 0, boards: 1, iron: 2, trim: 3, leaf: 4, glass: 5, wood: 6, brick: 7 }

/** Numbers for the graphics card, as many as it takes. */
class Numbers {
  data = new Float32Array(1 << 16)
  size = 0

  /** Where the next `count` of them go. */
  take(count) {
    if (this.size + count > this.data.length) {
      const more = new Float32Array(this.data.length * 2)
      more.set(this.data)
      this.data = more
    }
    this.size += count
    return this.size - count
  }

  get all() {
    return this.data.subarray(0, this.size)
  }
}

class Shape {
  #points = new Numbers()
  /** Where what's built next goes: a place, and which way it faces. */
  place = { at: [0, 0, 0], turn: 0 }

  world([x, y, z]) {
    const { at, turn } = this.place, c = Math.cos(turn), s = Math.sin(turn)
    return [at[0] + x * c + z * s, at[1] + y, at[2] - x * s + z * c]
  }

  facing([x, y, z]) {
    const c = Math.cos(this.place.turn), s = Math.sin(this.place.turn)
    return [x * c + z * s, y, -x * s + z * c]
  }

  point(at, normal, u, v, paint, tone, seed = 0) {
    const i = this.#points.take(11), { data } = this.#points
    data[i] = at[0]
    data[i + 1] = at[1]
    data[i + 2] = at[2]
    data[i + 3] = normal[0]
    data[i + 4] = normal[1]
    data[i + 5] = normal[2]
    data[i + 6] = u
    data[i + 7] = v
    data[i + 8] = paint
    data[i + 9] = tone
    data[i + 10] = seed
  }

  /** Corners go round. The picture on it runs along the first side, and up the last. */
  face(corners, paint, tone, { u = 0, v = 0, seed = 0, normal } = {}) {
    const flat = normal ?? unit(cross(sub(corners[1], corners[0]), sub(corners.at(-1), corners[0])))
    const across = unit(sub(corners[1], corners[0])), up = cross(flat, across)
    const turned = this.facing(flat)
    const points = corners.map(corner => {
      const from = sub(corner, corners[0])
      return [this.world(corner), dot(from, across) + u, dot(from, up) + v]
    })
    for (let i = 1; i < corners.length - 1; i++) {
      for (const [at, x, y] of [points[0], points[i], points[i + 1]]) this.point(at, turned, x, y, paint, tone, seed)
    }
  }

  box([x0, y0, z0], [x1, y1, z1], paint, tone, seed = 0) {
    const how = { v: y0, seed }
    this.face([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], paint, tone, { ...how, u: x0 })
    this.face([[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], paint, tone, { ...how, u: z0 })
    this.face([[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], paint, tone, { ...how, u: -z1 })
    this.face([[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], paint, tone, { seed })
  }

  /** Something made before, set down here at another size. */
  stamp(made, size) {
    const { at, turn } = this.place, c = Math.cos(turn), s = Math.sin(turn)
    const start = this.#points.take(made.length), { data } = this.#points
    data.set(made, start)
    for (let i = start; i < start + made.length; i += 11) {
      const x = data[i] * size, z = data[i + 2] * size, nx = data[i + 3], nz = data[i + 5]
      data[i] = at[0] + x * c + z * s
      data[i + 1] = at[1] + data[i + 1] * size
      data[i + 2] = at[2] - x * s + z * c
      data[i + 3] = nx * c + nz * s
      data[i + 5] = -nx * s + nz * c
    }
  }

  get data() {
    return this.#points.all
  }
}

/** A roof with a ridge, and the wall that fills each end of it. `along` is the way the ridge runs. */
function roof(shape, { x0, x1, z0, z1, y, rise, along, tone, wall, seed }) {
  const { iron, boards, trim } = PAINTS, out = 0.38, thick = 0.16
  // Drawn with the ridge running along x, and turned when it doesn't.
  const wide = along === 'x' ? x1 - x0 : z1 - z0, deep = along === 'x' ? z1 - z0 : x1 - x0
  const middle = [(x0 + x1) / 2, (z0 + z1) / 2]
  const put = ([a, h, b]) => along === 'x' ? [middle[0] + a, y + h, middle[1] + b] : [middle[0] + b, y + h, middle[1] - a]
  const l = wide / 2 + out, half = deep / 2, fall = rise / half, d = half + out, low = -out * fall
  for (const side of [1, -1]) {
    const eave = [[-l * side, low, d * side], [l * side, low, d * side], [l * side, rise, 0], [-l * side, rise, 0]]
    shape.face(eave.map(put), iron, tone, { seed })
    shape.face([[-l * side, low - thick, d * side], [l * side, low - thick, d * side], [l * side, low, d * side], [-l * side, low, d * side]].map(put), trim, 0.8)
    // The end of the ridge: boards up to the point, and a pale edge along the iron.
    const end = wide / 2 * side
    shape.face([[end, 0, half * side], [end, 0, -half * side], [end, rise, 0]].map(put), boards, wall, { v: y, seed })
    for (const edge of [1, -1]) {
      const at = l * side
      shape.face([[at, low - thick - 0.06, d * edge], [at, rise - thick - 0.06, 0], [at, rise + 0.02, 0], [at, low + 0.02, d * edge]].map(put), trim, 1, { normal: put([side, 0, 0]).map((v, i) => v - put([0, 0, 0])[i]) })
    }
  }
  shape.box(put([-l, rise - 0.05, along === 'x' ? 0.12 : -0.12]).map((v, i) => i === 1 ? v : v), put([l, rise + 0.07, along === 'x' ? -0.12 : 0.12]), iron, tone, seed)
}

/** A frame round a hole in a wall that faces you, with what's in it. */
function opening(shape, { x, y, z, wide, high, frame = 0.13, bars = [1, 1] }) {
  const { trim, glass } = PAINTS, l = x - wide / 2, r = x + wide / 2, t = y + high, f = z + 0.09
  shape.face([[l, y, z + 0.02], [r, y, z + 0.02], [r, t, z + 0.02], [l, t, z + 0.02]], glass, 0.5)
  shape.box([l - frame, y - frame, z], [l, t + frame, f], trim, 1)
  shape.box([r, y - frame, z], [r + frame, t + frame, f], trim, 1)
  shape.box([l - frame, t, z], [r + frame, t + frame + 0.04, f + 0.03], trim, 1)
  shape.box([l - frame - 0.08, y - frame, z], [r + frame + 0.08, y, f + 0.12], trim, 1)
  for (let i = 1; i < bars[0]; i++) shape.box([l + wide * i / bars[0] - 0.03, y, z], [l + wide * i / bars[0] + 0.03, t, z + 0.06], trim, 1)
  for (let i = 1; i < bars[1]; i++) shape.box([l, y + high * i / bars[1] - 0.03, z], [r, y + high * i / bars[1] + 0.03, z + 0.06], trim, 1)
}

/** One cottage, and where its lights are. */
function cottage(shape, plant, hill, site, pane, roll) {
  const { boards, iron, trim, wood, brick } = PAINTS
  const wide = roll(7.4, 8.6), deep = roll(4.6, 5.3), walls = 3.2, seed = roll()
  const kind = ['side', 'front', 'villa', 'villa', 'front'][Math.floor(roll(0, 5))]
  const side = roll() < 0.5 ? -1 : 1
  const wall = roll(), tin = roll(), front = deep / 2
  const at = hill.point(site.x, site.q)
  at[1] += 0.65
  shape.place = { at, turn: site.turn }
  const l = -wide / 2, r = wide / 2, how = { seed }
  const under = (x, z) => { const [wx, , wz] = shape.world([x, 0, z]); return hill.on(wx, wz) - at[1] }

  // The walls, and what holds them up on the downhill side.
  const foot = Math.min(under(l, front + 1.2), under(r, front + 1.2)) - 0.4
  shape.box([l, 0, -front], [r, walls, front], boards, wall, seed)
  if (roll() < 0.55) {
    shape.box([l + 0.08, foot, -front], [r - 0.08, 0, front - 0.12], wood, 0.25, 1)
  } else {
    shape.box([l + 0.3, foot, -front], [r - 0.3, 0, -front + 2.2], wood, 0, 0)
    for (let i = 0; i < 5; i++) {
      const x = mix(l + 0.16, r - 0.16, i / 4)
      shape.box([x - 0.12, foot, front - 0.36], [x + 0.12, 0, front - 0.12], wood, 0.7)
    }
    shape.box([l, -0.26, front - 0.4], [r, 0, front], wood, 0.6)
  }

  const windowX = side * (wide / 2 - pane.wide / 2 - (kind === 'villa' ? 0.62 : 0.85))
  const doorX = -side * (wide / 2 - (kind === 'side' ? 1.7 : 1.45))
  let glassZ = front
  const rise = roll(1.55, 2.1)
  if (kind === 'side') {
    roof(shape, { x0: l, x1: r, z0: -front, z1: front, y: walls, rise, along: 'x', tone: tin, wall, seed })
  } else if (kind === 'front') {
    roof(shape, { x0: l, x1: r, z0: -front, z1: front, y: walls, rise: rise + 0.55, along: 'z', tone: tin, wall, seed })
    opening(shape, { x: 0, y: walls + 0.75, z: front, wide: 0.6, high: 0.6, bars: [2, 2] })
  } else {
    // A bay with the good window in it, and a veranda along the rest.
    glassZ = front + 1.25
    const inner = windowX - side * (pane.wide / 2 + 0.62), x0 = Math.min(inner, side * wide / 2), x1 = Math.max(inner, side * wide / 2)
    shape.box([x0, 0, front - 0.1], [x1, walls, glassZ], boards, wall, seed)
    shape.box([x0 + 0.08, foot, front - 0.1], [x1 - 0.08, 0, glassZ - 0.08], wood, 0.25, 1)
    roof(shape, { x0: l, x1: r, z0: -front, z1: front, y: walls, rise, along: 'x', tone: tin, wall, seed })
    roof(shape, { x0, x1, z0: 0, z1: glassZ, y: walls, rise: Math.min(rise, 1.75), along: 'z', tone: tin, wall, seed })
    const v0 = side > 0 ? l : x1, v1 = side > 0 ? x0 : r
    shape.face([[v0 - 0.1, walls - 0.62, glassZ + 0.2], [v1 + 0.1, walls - 0.62, glassZ + 0.2], [v1 + 0.1, walls - 0.02, front], [v0 - 0.1, walls - 0.02, front]], iron, tin, how)
    shape.box([v0 - 0.1, walls - 0.78, glassZ + 0.1], [v1 + 0.1, walls - 0.62, glassZ + 0.2], trim, 1)
    for (const x of [v0 + 0.1, (v0 + v1) / 2, v1 - 0.1]) shape.box([x - 0.06, 0, glassZ - 0.02], [x + 0.06, walls - 0.7, glassZ + 0.1], trim, 1)
    shape.box([v0, -0.2, front - 0.1], [v1, 0, glassZ + 0.12], wood, 0.8)
  }
  opening(shape, { x: windowX, y: pane.sill, z: glassZ, wide: pane.wide, high: pane.high, frame: 0.15 })

  // The front door has a light over it, and stands on the top step.
  shape.box([doorX - 0.5, 0, front], [doorX + 0.5, 2.05, front + 0.05], trim, roll(0.05, 0.4))
  shape.box([doorX - 0.62, 0, front], [doorX - 0.5, 2.62, front + 0.09], trim, 1)
  shape.box([doorX + 0.5, 0, front], [doorX + 0.62, 2.62, front + 0.09], trim, 1)
  shape.box([doorX - 0.62, 2.5, front], [doorX + 0.62, 2.62, front + 0.09], trim, 1)
  shape.face([[doorX - 0.5, 2.08, front + 0.03], [doorX + 0.5, 2.08, front + 0.03], [doorX + 0.5, 2.5, front + 0.03], [doorX - 0.5, 2.5, front + 0.03]], PAINTS.glass, 0.5)

  if (roll() < 0.75) {
    const x = roll(-0.3, 0.3) * wide
    shape.box([x - 0.34, walls + 0.4, -0.9], [x + 0.34, walls + rise + 0.95, -0.3], brick, 0.5, seed)
    shape.box([x - 0.42, walls + rise + 0.95, -0.98], [x + 0.42, walls + rise + 1.1, -0.22], brick, 0.7, seed)
    shape.box([x - 0.13, walls + rise + 1.1, -0.72], [x + 0.13, walls + rise + 1.5, -0.46], brick, 0.2, seed)
  }

  const edge = kind === 'villa' ? glassZ + 0.1 : front
  shape.box([doorX - 0.75, -0.16, edge], [doorX + 0.75, 0, edge + 1], wood, 0.8)
  for (const x of [doorX - 0.67, doorX + 0.67]) shape.box([x - 0.06, foot, edge + 0.84], [x + 0.06, 0, edge + 0.96], wood, 0.7)
  const gate = steps(shape, hill, doorX, edge)

  const world = point => shape.world(point)
  const lit = {
    middle: world([windowX, pane.sill + pane.high / 2, glassZ + 0.03]),
    normal: shape.facing([0, 0, 1]),
    across: shape.facing([1, 0, 0]),
    corners: [[-1, 0], [1, 0], [1, 1], [-1, 1]].map(([x, y]) => world([windowX + x * pane.wide / 2, pane.sill + y * pane.high, glassZ + 0.03])),
    over: [[-0.5, 2.08], [0.5, 2.08], [0.5, 2.5], [-0.5, 2.5]].map(([x, y]) => world([doorX + x, y, front + 0.04])),
    door: world([doorX - Math.sign(doorX) * 1, 0, front + 0.3]),
  }
  garden(shape, plant, hill, site, { l, r, front: glassZ, windowX, doorX, gate }, roll)
  return lit
}

/** Down from the door along the front of the house, on the window's side, and where they reach the ground. */
function steps(shape, hill, door, z) {
  const { wood } = PAINTS, way = -Math.sign(door), from = door + way * 0.75, near = z + 0.95
  const ground = x => { const [wx, , wz] = shape.world([x, 0, z + 0.5]); return hill.on(wx, wz) - shape.place.at[1] }
  let long = 0.6
  while (long < 5 && -ground(from + way * long) > long * 0.92) long += 0.15
  const drop = -ground(from + way * long), count = Math.max(2, Math.round(drop / 0.21))
  const x = t => from + way * long * t
  for (let i = 0; i < count; i++) {
    const y = -drop * (i + 1) / count, a = Math.min(x(i / count), x((i + 1.25) / count)), b = Math.max(x(i / count), x((i + 1.25) / count))
    shape.box([a, y - 0.05, z + 0.06], [b, y, near], wood, 1)
  }
  for (const at of [z + 0.04, near]) {
    const slope = (y0, y1) => [[x(0), y0, at], [x(1), y0 - drop, at], [x(1), y1 - drop, at], [x(0), y1, at]]
    const how = { normal: [0, 0, 1] }
    shape.face(slope(-0.42, -0.14), wood, 0.6, how)
    shape.face(slope(0.84, 0.93), wood, 0.95, how)
    shape.face([[x(0), 0.93, at - 0.08], [x(1), 0.93 - drop, at - 0.08], [x(1), 0.93 - drop, at], [x(0), 0.93, at]], wood, 0.95, { normal: [0, 1, 0] })
    const posts = Math.max(1, Math.round(long / 1.1))
    for (let i = 0; i <= posts; i++) shape.box([x(i / posts) - 0.04, -drop * i / posts - 0.4, at - 0.08], [x(i / posts) + 0.04, -drop * i / posts + 0.9, at], wood, 0.95)
  }
  return x(1)
}

/** What's round the house. Nothing tall goes in front of the window. */
function garden(shape, plant, hill, site, { l, r, front, windowX, doorX, gate }, roll) {
  const { trim, wood } = PAINTS
  const row = Math.round(site.q), house = shape.place
  const ground = (x, z) => { const [wx, , wz] = shape.world([x, 0, z]); return [wx, hill.on(wx, wz), wz] }
  const put = (x, z, make) => {
    shape.place = { at: ground(x, z), turn: roll(0, 6.3) }
    make()
    shape.place = house
  }
  if (roll() < 0.6) {
    // A fence along the lane, with a gap for the steps.
    const pale = roll() < 0.6
    for (let x = l - 1.2; x < r + 1.2; x += 0.42) {
      if (Math.abs(x - gate) < 0.8) continue
      const [wx] = shape.world([x, 0, front + 2]), q = row - 0.29
      shape.place = { at: hill.point(wx, q), turn: house.turn }
      if (pale) shape.box([-0.11, -0.2, -0.03], [0.11, 0.95, 0.03], trim, 0.9)
      else shape.box([-0.05, -0.2, -0.05], [0.05, 1, 0.05], wood, 0.8)
      const next = hill.point(wx + 0.42, q), rail = sub(next, shape.place.at)
      shape.place.turn = 0
      for (const up of pale ? [0.3, 0.72] : [0.35, 0.65, 0.92]) shape.face([[0, up, 0], [rail[0], rail[1] + up, rail[2]], [rail[0], rail[1] + up + 0.08, rail[2]], [0, up + 0.08, 0]], pale ? trim : wood, 0.9)
      shape.place = house
    }
  }
  for (let i = 0; i < 5; i++) {
    const x = roll(l - 1, r + 1)
    if (Math.abs(x - doorX) > 1.2) put(x, front + roll(0.5, 1.6), () => plant(shape, 'bush', roll(0.35, 0.65)))
  }
  if (roll() < 0.7) put(doorX + Math.sign(doorX) * 1.5, front + 1.2, () => plant(shape, 'flax', roll(0.9, 1.3)))
  const free = -Math.sign(windowX)
  const choice = roll()
  if (choice < 0.42) put((free < 0 ? l : r) + free * roll(1, 1.7), roll(-1, 1.4), () => plant(shape, 'cabbageTree', roll(4.4, 6.6)))
  else if (choice < 0.6) put((free < 0 ? l : r) + free * 1.5, roll(-2, -0.5), () => plant(shape, 'tree', roll(3.6, 5)))
  else if (choice < 0.72) {
    // Somewhere to hang the washing.
    put((free < 0 ? l : r) + free * 1.9, 0.6, () => {
      shape.box([-0.05, -0.3, -0.05], [0.05, 2.3, 0.05], trim, 0.5)
      for (let i = 0; i < 4; i++) {
        shape.place.turn += Math.PI / 2
        shape.box([0, 2.1, -0.03], [1.5, 2.16, 0.03], trim, 0.5)
        for (const out of [0.75, 1.4]) shape.face([[out, 2.14, 0], [0, 2.14, -out], [0, 2.17, -out], [out, 2.17, 0]], trim, 0.4)
      }
    })
  } else if (choice < 0.84) {
    put((free < 0 ? l : r) + free * 1.2, -0.6, () => {
      for (let i = 0; i < 12; i++) {
        const a = i / 12 * Math.PI * 2, b = (i + 1) / 12 * Math.PI * 2, R = 0.95
        const p = [Math.sin(a) * R, Math.cos(a) * R], n = [Math.sin(b) * R, Math.cos(b) * R]
        shape.face([[p[0], -0.6, p[1]], [n[0], -0.6, n[1]], [n[0], 1.9, n[1]], [p[0], 1.9, p[1]]], PAINTS.iron, 0.95, { u: i * 0.5 })
        shape.face([[p[0], 1.9, p[1]], [n[0], 1.9, n[1]], [0, 2.15, 0]], PAINTS.iron, 0.95)
      }
    })
  }
}

// What grows

const around = roll => { const up = roll(-1, 1), a = roll(0, 6.283), s = Math.sqrt(1 - up * up); return [Math.cos(a) * s, up, Math.sin(a) * s] }

/** A blade from `at`, lit as if it were part of something round. */
function blade(shape, at, way, length, wide, tone, normal) {
  const across = unit(cross(way, Math.abs(way[1]) > 0.9 ? [1, 0, 0] : [0, 1, 0])), facing = shape.facing(normal)
  for (const point of [add(at, across, -wide), add(at, across, wide), add(at, way, length)]) shape.point(shape.world(point), facing, 0, 0, PAINTS.leaf, tone)
}

/** Leaves over the outside of something round, thicker on top. */
function leaves(shape, middle, [wide, high, deep], count, size, tone, roll) {
  for (let i = 0; i < count; i++) {
    const out = around(roll), at = add(middle, [out[0] * wide, out[1] * high, out[2] * deep], roll(0.72, 1.02))
    const normal = unit([out[0] / wide, out[1] / high + 0.25, out[2] / deep])
    blade(shape, at, unit(add(add(out, around(roll), 0.9), [0, 0.25, 0])), size * roll(0.6, 1.3), size * roll(0.3, 0.55), tone * roll(0.6, 1.2), normal)
  }
}
const bush = (shape, size, roll) => leaves(shape, [0, size * 0.5, 0], [size * 1.1, size * 0.8, size], 66, 0.07 + size * 0.15, roll(0.25, 0.6), roll)

function flax(shape, size, roll) {
  for (let i = 0; i < 26; i++) {
    const a = roll(0, 6.283), lean = roll(0.15, 0.95), way = unit([Math.cos(a) * lean, 1, Math.sin(a) * lean])
    blade(shape, [Math.cos(a) * 0.12, -0.1, Math.sin(a) * 0.12], way, size * roll(0.8, 1.25), 0.055, roll(0.4, 0.8), unit([way[0], 0.7, way[2]]))
  }
}

/** Ti kouka: bare arms, and a burst of blades at the end of each. */
function cabbageTree(shape, high, roll) {
  const { wood } = PAINTS
  const limb = (from, to, thick) => {
    const w = thick / 2
    shape.face([add(from, [-w, 0, w]), add(from, [w, 0, w]), add(to, [w * 0.7, 0, w * 0.7]), add(to, [-w * 0.7, 0, w * 0.7])], wood, 0.5)
    shape.face([add(from, [-w, 0, -w]), add(from, [-w, 0, w]), add(to, [-w * 0.7, 0, w * 0.7]), add(to, [-w * 0.7, 0, -w * 0.7])], wood, 0.5)
    shape.face([add(from, [w, 0, w]), add(from, [w, 0, -w]), add(to, [w * 0.7, 0, -w * 0.7]), add(to, [w * 0.7, 0, w * 0.7])], wood, 0.5)
  }
  const fork = [roll(-0.25, 0.25), high * roll(0.42, 0.55), roll(-0.2, 0.2)], arms = Math.floor(roll(2, 5))
  limb([0, -0.4, 0], fork, 0.34)
  for (let i = 0; i < arms; i++) {
    const a = i / arms * 6.283 + roll(0, 1), reach = high * roll(0.12, 0.23)
    const head = [fork[0] + Math.cos(a) * reach, high * roll(0.76, 1), fork[2] + Math.sin(a) * reach]
    limb(fork, head, 0.2)
    for (let j = 0; j < 58; j++) {
      const way = around(roll)
      way[1] = way[1] * 0.85 + 0.12
      blade(shape, head, unit(way), roll(0.85, 1.25), 0.05, roll(0.45, 1), unit([way[0], way[1] + 0.5, way[2]]))
    }
  }
}

/** Something round and dark that's been there longer than the houses. */
function tree(shape, high, roll) {
  shape.box([-0.16, -0.5, -0.16], [0.16, high * 0.5, 0.16], PAINTS.wood, 0.3)
  const tone = roll(0.15, 0.45)
  for (let i = 0; i < 5; i++) {
    const a = roll(0, 6.283), out = high * roll(0.05, 0.24), size = high * roll(0.17, 0.27)
    leaves(shape, [Math.cos(a) * out, high * roll(0.48, 0.82), Math.sin(a) * out], [size, size * 0.72, size], 75, 0.46, tone, roll)
  }
}

/** A macrocarpa, in flat shelves, blown over by the same wind all its life. */
function macrocarpa(shape, high, roll) {
  shape.box([-0.3, -1, -0.3], [0.3, high * 0.55, 0.3], PAINTS.wood, 0.15)
  for (let i = 0; i < 9; i++) {
    const up = mix(0.3, 0.98, i / 8), reach = high * 0.42 * Math.sin(Math.PI * (0.25 + 0.6 * up))
    const lean = high * 0.16 * up, a = roll(0, 6.283)
    leaves(shape, [lean + Math.cos(a) * reach * 0.6, high * up, Math.sin(a) * reach * 0.4], [reach * roll(0.7, 1), high * 0.085, reach * 0.6], 120, 0.7, roll(0.05, 0.22), roll)
  }
}

/** A few of each plant, grown once, to be set out many times over. */
function nursery(roll) {
  const several = (count, size, grow) => ({ size, made: Array.from({ length: count }, () => {
    const shape = new Shape()
    grow(shape, size, roll)
    return shape.data
  }) })
  const beds = { bush: several(6, 0.8, bush), flax: several(4, 1.2, flax), cabbageTree: several(6, 5.5, cabbageTree), tree: several(5, 5.5, tree), macrocarpa: several(4, 9, macrocarpa) }
  return (shape, kind, size) => shape.stamp(beds[kind].made[Math.floor(roll(0, beds[kind].made.length))], size / beds[kind].size)
}

// The whole place, for this many houses in a picture this shape

function placed(high, aspect) {
  const hill = land(high)
  const up = high / 2 / (Math.cos(TILT) + Math.sin(TILT) / SLOPE)
  const aim = [0, up, -up / SLOPE]
  const far = high / 2 / Math.tan(EYE / 2)
  const camera = looking(add(aim, [0, Math.sin(TILT), Math.cos(TILT)], far), aim)
  return { hill, aim, far, matrix: times(lens(aspect, 1, high * 8), camera.view) }
}
function lens(aspect, near, far) {
  const f = 1 / Math.tan(EYE / 2)
  return new Float32Array([f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, 2 * far * near / (near - far), 0])
}

/** The smallest hill with room for `count`, and who goes where, from left to right. */
function settle(count, aspect) {
  for (let high = 66; ; high *= 1.025) {
    const whole = placed(high, aspect), { hill, matrix } = whole
    const roll = dice(7), sites = []
    for (let row = 1; row < high / 8; row++) {
      for (let i = -30; i <= 30; i++) {
        const x = (i + (row % 2) * 0.5 + roll(-0.09, 0.09)) * GAP, q = row + roll(-0.02, 0.08), turn = roll(-0.34, 0.34), likes = roll(), empty = roll() < 0.13
        if (empty || Math.abs(x) > high * aspect * 0.7) continue
        const at = hill.point(x, q), [u, v] = seen(matrix, at)
        const side = 6.4 / high / aspect
        if (q * RUN * SLOPE > hill.top(x) - 7 || u < side || u > 1 - side || v > 0.955) continue
        const off = Math.hypot((u - 0.5) * aspect * 0.8, v - 0.62) + likes * 0.06
        sites.push({ x, q, turn, off, u, row })
      }
    }
    if (sites.length < count) continue
    const chosen = sites.sort((a, b) => a.off - b.off).slice(0, count).sort((a, b) => a.u - b.u)
    return { ...whole, high, sites: chosen }
  }
}

function build(count, aspect) {
  const place = settle(count, aspect), { hill, high, sites } = place
  const shape = new Shape(), roll = dice(31), plant = nursery(roll)
  const wide = high * Math.max(aspect, 1) * 0.5 + 40

  // The ground, with a line of points along every edge of every lane.
  const levels = [-0.5, -0.31, -0.295, -0.24, -0.17, 0.03, 0.24, 0.36, 0.485], step = 4
  const rows = Math.ceil(high * 0.66 / (RUN * SLOPE)) + 3
  const qs = []
  for (let row = -4; row <= rows; row++) for (const level of levels) qs.push(row + level)
  const across = Math.ceil(wide * 2 / step)
  const grid = qs.map(q => Array.from({ length: across + 1 }, (_, i) => hill.point(-wide + i * step, q)))
  const upright = (i, j) => unit(cross(sub(grid[j][Math.min(i + 1, across)], grid[j][Math.min(i, across - 1)]), sub(grid[Math.min(j + 1, qs.length - 1)][i], grid[Math.min(j, qs.length - 2)][i])))
  const normals = grid.map((line, j) => line.map((_, i) => upright(i, j)))
  for (let j = 1; j < qs.length; j++) {
    for (let i = 0; i < across; i++) {
      for (const [x, y] of [[i, j - 1], [i + 1, j - 1], [i + 1, j], [i, j - 1], [i + 1, j], [i, j]]) shape.point(grid[y][x], normals[y][x], grid[y][x][0], qs[y], PAINTS.ground, 0)
    }
  }

  // Every window's the shape of the picture, so the picture was a window all along.
  const like = clamp(aspect, 0.72, 1.7), panes = { high: Math.sqrt(4.7 / like), wide: Math.sqrt(4.7 * like) }
  panes.sill = Math.min(0.85, 2.95 - panes.high)
  const lights = sites.map(site => cottage(shape, plant, hill, site, panes, roll))

  const near = (x, q, side, front) => sites.some(site => Math.abs(site.x - x) < side && q - site.q > -front && q - site.q < 0.55)
  // Old trees along the top, and scrub on the banks.
  for (let i = 0; i < 2 + aspect * 4; i++) {
    const at = roll(-0.5, 0.5) * high * aspect, q = hill.top(at) / (RUN * SLOPE) - roll(0.1, 0.5)
    if (near(at, q, 9, 1.4)) continue
    shape.place = { at: hill.point(at, q), turn: roll(-0.5, 0.5) }
    roll() < 0.62 ? plant(shape, 'macrocarpa', roll(7, 11)) : plant(shape, 'cabbageTree', roll(6, 8.5))
  }
  const scrub = Math.min(420, high * high * aspect / 38)
  for (let i = 0; i < scrub; i++) {
    const at = roll(-0.6, 0.6) * high * aspect, row = Math.floor(roll(-1, rows)), q = row + roll(0.24, 0.47)
    if (q * RUN * SLOPE > hill.top(at) + 4 || near(at, q, 5, 0.3)) continue
    shape.place = { at: hill.point(at, q), turn: roll(0, 6) }
    const kind = roll(), open = !near(at, q, 7.5, 1.6)
    if (kind < 0.2 && open) plant(shape, 'tree', roll(4.5, 7.5))
    else if (kind < 0.3 && open) plant(shape, 'cabbageTree', roll(4.5, 7))
    else if (kind < 0.42) plant(shape, 'flax', roll(1.2, 1.9))
    else plant(shape, 'bush', roll(0.5, 1.25))
  }

  return { ...place, count, aspect, panes, lights, shape: shape.data, water: lights.map((light, i) => trickle(hill, sites, sites[i], light.door, roll)) }
}

/** The way water finds down from a door: over the banks, along the lanes, and round whoever lives below. */
function trickle(hill, sites, site, door, roll) {
  const points = []
  let x = door[0], q = hill.rows(door[0], door[2])
  const go = (toX, toQ) => {
    const count = Math.max(1, Math.round(Math.hypot(toX - x, (toQ - q) * RUN) / 0.4)), from = [x, q]
    for (let i = 1; i <= count; i++) points.push([mix(from[0], toX, i / count), mix(from[1], toQ, i / count)]);
    [x, q] = [toX, toQ]
  }
  for (let row = site.row; row > -2; row--) {
    go(x + roll(-0.8, 0.8), row - 0.35)
    const clear = at => sites.every(other => other.row !== row - 1 || Math.abs(other.x - at) > 6)
    let along = 0
    while (along < 16 && !clear(x + along) && !clear(x - along)) along += 0.4
    const way = clear(x + along) ? 1 : -1
    go(x + way * along * 0.8, row - 0.41)
    go(x + way * along * 0.2, row - 0.58)
    go(x + roll(-0.9, 0.9), row - 0.9)
  }
  // It has no corners, and it's never quite straight.
  return points.map((_, i) => {
    const near = points.slice(Math.max(0, i - 3), i + 4), [x, q] = [0, 1].map(part => near.reduce((sum, point) => sum + point[part], 0) / near.length)
    return add(hill.point(x + 0.45 * noise(i * 0.16, door[0]) + 0.15 * noise(i * 0.5, door[2]), q), [0, 0.09, 0])
  })
}

// Light

const NOISE = `
float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
float rough(vec2 p) { return .5 * noise(p) + .25 * noise(p * 2.03 + 7.) + .125 * noise(p * 4.1 + 3.) + .0625 * noise(p * 8.2); }`

/** What the eye makes of so much light, in so little. */
const SIGHT = `
vec3 sight(vec3 light, vec2 frame) {
  float grey = dot(light, vec3(.25, .5, .25));
  light = mix(light, grey * vec3(.58, .85, 1.32), .62);          // there's not much colour by moonlight
  vec2 off = (frame - vec2(.5, .56)) * vec2(1., 1.06);
  light *= 1. - .8 * smoothstep(.12, .62, dot(off, off) * 1.6);
  light = 1. - exp(-light);
  vec3 shown = pow(light, vec3(1. / 2.2));
  shown = mix(vec3(.0196, .0235, .0353), vec3(1.), shown);
  return shown + (hash(gl_FragCoord.xy) + hash(gl_FragCoord.yx + 17.3) - 1.) / 200.;
}`

const SKY_VERTEX = `#version 300 es
out vec2 uv;
void main() { uv = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2.; gl_Position = vec4(uv * 2. - 1., .99999, 1); }`

/** The Southern Cross and its pointers, in degrees from the foot of the cross, and how bright. */
const CROSS = [[0, 0, 1], [-0.55, 6, 0.8], [-2.55, 3.45, 0.85], [1.5, 4.35, 0.45], [0.62, 2.7, 0.22], [-15.2, 1.2, 1.1], [-11.4, 2.2, 0.85]].map(([x, y, bright]) => {
  const size = 0.0098, turn = 0.62
  return [(x * Math.cos(turn) - y * Math.sin(turn)) * size, (x * Math.sin(turn) + y * Math.cos(turn)) * size, bright]
})

const SKY = `#version 300 es
precision highp float;
in vec2 uv; out vec4 shown;
uniform vec3 right, up, back; uniform vec2 open; uniform float dot_;
${NOISE}${SIGHT}
vec3 star(vec2 at, float cell, float rare) {
  vec2 i = floor(at / cell), f = at / cell - i, where = .15 + .7 * vec2(hash(i), hash(i + 41.7));
  float bright = max(0., pow(hash(i + 9.1), rare) - .03), size = dot_ * (.50 + .55 * bright) / cell;
  float d = length(f - where) / size;
  return mix(vec3(1., .86, .7), vec3(.72, .85, 1.), hash(i + 3.3)) * bright * exp(-d * d * 1.6);
}
void main() {
  vec2 frame = uv * 2. - 1.;
  vec3 way = normalize(right * frame.x * open.x + up * frame.y * open.y - back);
  vec2 at = vec2(way.x / -way.z, way.y / -way.z) + vec2(0., ${TILT.toFixed(3)});
  float high = at.y;                                            // 0 is the middle of the picture
  vec3 light = mix(vec3(.0040, .0080, .0185), vec3(.0004, .0010, .0032), smoothstep(-.02, .23, high));
  light += vec3(.0070, .0105, .0160) * exp(-length((at - vec2(-.42, .10)) * vec2(1., 1.7)) * 4.6);
  float milky = exp(-pow((at.y - .19 - at.x * .30) * 9., 2.));
  light += vec3(.0030, .0040, .0062) * milky * (.25 + rough(at * 14. + 4.));
  float veil = smoothstep(.42, .78, rough(at * vec2(5., 15.) + 11.)) * smoothstep(.30, .06, high);
  float clear = (1. - .75 * veil) * smoothstep(-.02, .07, high);
  vec3 stars = star(at, .0105, 22.) * .34 * clear + star(at + 3.7, .034, 11.) * 1.0 * clear;
  stars += star(at + 9.1, .0062, 7.) * .16 * milky * clear;
  light += vec3(.0022, .0036, .0066) * veil;
  vec2 cross = at - vec2(CROSS_AT);
  ${CROSS.map(([x, y, bright]) => `stars += vec3(.80, .90, 1.) * ${bright.toFixed(2)} * 1.7 * clear * exp(-pow(length(cross - vec2(${x.toFixed(5)}, ${y.toFixed(5)})) / dot_ / ${(0.75 + bright * 0.42).toFixed(2)}, 2.));`).join('\n  ')}
  shown = vec4(sight(light + stars, uv), min(1., stars.b * 4.));    // how much of it twinkles
}`

const VERTEX = `#version 300 es
layout(location = 0) in vec3 at; layout(location = 1) in vec3 normal; layout(location = 2) in vec2 along; layout(location = 3) in vec3 paint;
uniform mat4 camera, moon;
out vec3 world, facing, shade; out vec2 where; flat out vec3 kind;
void main() { world = at; facing = normal; where = along; kind = paint; shade = (moon * vec4(at, 1)).xyz * .5 + .5; gl_Position = camera * vec4(at, 1); }`

const DEPTH = `#version 300 es
precision mediump float;
void main() {}`

const PAINT = `#version 300 es
precision highp float; precision highp sampler2DShadow; precision highp sampler2D;
in vec3 world, facing, shade; in vec2 where; flat in vec3 kind; out vec4 shown;
uniform vec3 eye, toMoon, back; uniform vec2 size, ranges; uniform float high, texel; uniform int fine;
uniform sampler2DShadow shadows; uniform sampler2D depths;
${NOISE}${SIGHT}
/** Grass, as fine as there's room to see. */
float grass(vec2 at) {
  float sum = 0., all = 0., weight = .5, wide = max(length(fwidth(at)), 1e-4);
  for (int i = 0; i < 6; i++) {
    float there = weight * (1. - smoothstep(.35, .9, wide));
    sum += there * noise(at);
    all += there;
    at = mat2(1.62, 1.18, -1.28, 1.74) * at + 5.3;
    wide *= 2.08;
    weight *= 1.15;
  }
  return all > 0. ? sum / all : .5;
}
float line(float x, float wide) { float w = max(fwidth(x), 1e-5); return clamp((abs(fract(x - .5) - .5) - wide) / w + .5, 0., 1.); }
float away(float depth) { float z = depth * 2. - 1.; return 2. * ranges.x * ranges.y / (ranges.y + ranges.x - z * (ranges.y - ranges.x)); }

float moonlit(vec3 n) {
  float seen = 0., turn = hash(gl_FragCoord.xy) * 6.2832;
  int taps = fine == 1 ? 20 : 8;
  float soft = texel * 2.6;
  for (int i = 0; i < taps; i++) {
    float r = sqrt((float(i) + .5) / float(taps)), a = float(i) * 2.39996 + turn;
    seen += texture(shadows, vec3(shade.xy + vec2(cos(a), sin(a)) * r * soft, shade.z - texel * .7));
  }
  return seen / float(taps);
}
/** How much of the sky gets into this corner. */
float open() {
  vec2 at = gl_FragCoord.xy / size;
  float mine = dot(eye - world, back), turn = hash(gl_FragCoord.yx + 3.1) * 6.2832, shut = 0.;
  float reach = min(1.7 / mine * .5 / ${Math.tan(EYE / 2).toFixed(5)}, .12);
  int taps = fine == 1 ? 14 : 6;
  for (int i = 0; i < taps; i++) {
    float r = (float(i) + .5) / float(taps), a = float(i) * 2.39996 + turn;
    float there = away(texture(depths, at + vec2(cos(a) * size.y / size.x, sin(a)) * r * reach).r);
    float nearer = mine - there;
    shut += smoothstep(.06, .7, nearer) * smoothstep(5., 1.6, nearer);
  }
  return 1. - .85 * shut / float(taps);
}

void main() {
  vec3 n = normalize(facing), toEye = normalize(eye - world);
  int is = int(kind.x + .5);
  if (dot(n, toEye) < 0. && is != 4) n = -n;
  float tone = kind.y, seed = kind.z, shine = 0., thin = 0.;
  vec3 colour = vec3(.5);
  if (is == 0) {
    vec2 ground = vec2(world.x, where.y * 14.5);
    float row = where.y - floor(where.y + .5), dry = rough(ground * .10 + 5.);
    float tufts = grass(ground * vec2(.75, .5));
    colour = mix(vec3(.075, .115, .055), vec3(.23, .23, .125), smoothstep(.25, .72, dry)) * max(.08, .52 + 1.7 * (tufts - .5));
    float bank = 1. - smoothstep(.72, .86, n.y);
    colour = mix(colour, vec3(.095, .09, .065) * (.4 + 1.2 * tufts), bank * .55);
    n = normalize(n + vec3(grass(ground * 1.7 + 9.) - .5, 0., grass(ground * 1.7 + 40.) - .5) * 1.3);
    float edge = (noise(world.xz * 1.4) - .5) * .018;
    float lane = smoothstep(-.505, -.495, row) * (1. - smoothstep(-.335, -.318, row + edge));
    vec3 tar = vec3(.20, .205, .215) * (.75 + .4 * noise(world.xz * 5.) + .15 * noise(world.xz * 21.));
    float kerb = smoothstep(-.345, -.335, row) * (1. - smoothstep(-.322, -.312, row));
    colour = mix(colour, tar, lane);
    colour = mix(colour, vec3(.42), kerb * .7);
    n = mix(n, normalize(facing), lane * .8);
  } else if (is == 1) {
    vec3 wall = tone < .3 ? vec3(.74, .72, .64) : tone < .5 ? vec3(.50, .60, .56) : tone < .68 ? vec3(.46, .55, .66) : tone < .84 ? vec3(.72, .60, .42) : vec3(.62, .34, .27);
    float fade = 1. - smoothstep(.25, .8, fwidth(where.y / .17)), lap = fract(where.y / .17);
    colour = wall * mix(.86, mix(.42, 1., smoothstep(0., .28, lap)) * (.93 + .12 * hash(vec2(floor(where.y / .17), seed))), fade);
    colour *= .86 + .24 * rough(where * vec2(.5, 1.6) + seed * 40.);
  } else if (is == 2) {
    vec3 tin = tone < .28 ? vec3(.25, .085, .065) : tone < .5 ? vec3(.12, .20, .15) : tone < .75 ? vec3(.24, .27, .32) : vec3(.55, .58, .62);
    float fade = 1. - smoothstep(.3, .9, fwidth(where.x / .22)), wave = sin(where.x / .22 * 6.2832);
    float rust = smoothstep(.55, .85, rough(where * vec2(.9, .5) + seed * 70.));
    colour = mix(tin, vec3(.30, .17, .11), rust * .45) * (1. + .42 * wave * fade) * (.9 + .2 * noise(where * vec2(.4, 1.1) + seed * 9.));
    colour *= mix(.72, 1., line(where.y / 1.9, .008));
    shine = mix(.55, .2, rust) * (1. + .5 * wave * fade);
  } else if (is == 3) {
    colour = mix(vec3(.24, .10, .09), vec3(.80, .79, .74), smoothstep(.0, .55, tone));
  } else if (is == 4) {
    colour = mix(vec3(.030, .052, .034), vec3(.115, .155, .09), tone);
    thin = .4;
  } else if (is == 5) {
    float up = clamp(reflect(-toEye, n).y * .5 + .5, 0., 1.);
    colour = vec3(.012);
    shine = .1;
    thin = -up;
  } else if (is == 6) {
    colour = mix(vec3(.05, .045, .04), vec3(.44, .41, .36), tone) * (.72 + .5 * noise(where * vec2(14., 1.2)));
    if (seed == 1.) colour *= mix(.25, 1., line(where.x / .19, .13));
  } else {
    colour = mix(vec3(.30, .15, .11), vec3(.42, .24, .18), hash(floor(where / vec2(.24, .09)))) * (.5 + tone) * mix(.6, 1., line(where.y / .09, .1));
  }

  float face = dot(n, toMoon), direct = thin > 0. ? (face * .5 + .5) * .8 : max(face, 0.);
  if (direct > 0.) direct *= moonlit(n);
  float sky = open();
  vec3 light = colour * (vec3(.70, .86, 1.12) * direct * 1.05 + vec3(.15, .26, .50) * (.42 + .58 * n.y) * .085 * sky * sky + vec3(.10, .12, .15) * max(-n.y, 0.) * .05);
  vec3 half_ = normalize(toMoon + toEye);
  light += vec3(.70, .86, 1.12) * shine * pow(max(dot(n, half_), 0.), 18.) * .9 * step(.001, direct);
  if (is == 5) light += mix(vec3(.0006, .0010, .0020), vec3(.0050, .0085, .0165), -thin) * (.8 + .4 * noise(where * 1.6 + seed));
  // Mist lies in the bottom of the valley, and the far end of the hill is further off.
  float low = exp(-max(world.y, 0.) / (high * .085)), far = clamp((dot(eye - world, back) / high - 1.75) / 1.1, 0., 1.);
  float veil = rough(vec2(world.x / high * 3.2, world.y / high * 9. + 2.));
  light = mix(light, vec3(.0065, .0115, .0220), clamp(low * .55 * veil * 1.5 + far * .22, 0., .75));
  shown = vec4(sight(light, gl_FragCoord.xy / size), 0);
}`

const GLOW_VERTEX = `#version 300 es
layout(location = 0) in vec3 at; layout(location = 1) in vec2 along; layout(location = 2) in vec3 what;   // which house, what this is, and how much of it
uniform mat4 camera; uniform vec2 size; uniform vec4 shows[${MOST}]; uniform vec4 wet[${MOST}]; uniform float now, dot_, inside; uniform int mine;
out vec2 where; out float depth, share; flat out vec4 lit; flat out int is, house; flat out vec2 run;
void main() {
  house = int(what.x + .5); is = int(what.y + .5); share = what.z;
  lit = house < ${MOST} ? shows[house] : vec4(0); run = house < ${MOST} ? wet[house].xy : vec2(0);
  lit.yzw *= 1. - .86 * lit.x;                      // a lamp drowns the rest out
  // A match trembles.
  lit.w *= .8 + .2 * sin(now * 31. + float(house) * 5.) * sin(now * 17. + float(house));
  where = along;
  gl_Position = camera * vec4(at, 1);
  depth = gl_Position.z / gl_Position.w * .5 + .5;
  if (is == 1) {
    float strength = clamp(lit.x + lit.y * .55 + lit.z * .42 + lit.w * .5, 0., 1.);
    // As wide as the window looks, but never too small to be a light.
    float wide = max(share / gl_Position.w / ${Math.tan(EYE / 2).toFixed(5)} * size.y * .5, 5.5 * dot_) * (1.7 + 2.3 * strength);
    gl_Position.xy += along * wide * 2. / size * gl_Position.w;
    if (strength <= 0.) gl_Position = vec4(2, 2, 2, 1);
  }
  if ((is == 0 || is == 2 || is == 4) && dot(lit, vec4(1)) <= 0. && inside <= 0.) gl_Position = vec4(2, 2, 2, 1);
  if (is == 3 && (run.y <= 0. || along.y > run.x + 1.)) gl_Position = vec4(2, 2, 2, 1);
  if (inside > 0. && (is != 0 || house != mine)) gl_Position = vec4(2, 2, 2, 1);
}`

const GLOW = `#version 300 es
precision highp float; precision highp sampler2D;
in vec2 where; in float depth, share; flat in vec4 lit; flat in int is, house; flat in vec2 run; out vec4 shown;
uniform sampler2D depths; uniform vec2 size; uniform float now, near;
uniform sampler2D view, still; uniform float inside;                 // when it's not 0, this is only the picture in my window, and how much of it to show
${NOISE}
const vec3 LAMP = vec3(1., .66, .27), COLD = vec3(.66, .84, 1.), GAS = vec3(.10, .32, 1.), FLAME = vec3(1., .44, .12);
void main() {
  if (is != 1) {
    float there = texture(depths, gl_FragCoord.xy / size).r;
    if (depth > there + near) discard;
  }
  if (inside > 0.) {
    shown = vec4(texture(view, vec2(where.x, 1. - where.y)).rgb, inside);
    return;
  }
  vec3 light = vec3(0);
  if (is == 0) {
    vec2 from = (where - vec2(.54, .80)) * vec2(1., .8);
    light += lit.x * vec3(1., .70, .33) * (.62 + .55 * exp(-dot(from, from) * 5.));
    light = mix(light, vec3(1., .93, .74), lit.x * .6 * exp(-dot(from, from) * 40.));
    light += lit.y * COLD * (.16 + 1.1 * smoothstep(.13, .09, abs(where.x - .80)) * smoothstep(.98, .90, where.y));
    vec2 ring = (where - vec2(.30, .24)) * vec2(1., 1.7);
    light += lit.z * (GAS * (.24 + 1.0 * exp(-dot(ring, ring) * 16.)) + vec3(.35, .7, 1.) * .9 * exp(-dot(ring, ring) * 130.));
    vec2 match = where - vec2(.42, .40);
    light += lit.w * (FLAME * (.20 + .8 * exp(-dot(match, match) * 22.)) + vec3(1., .8, .45) * exp(-dot(match, match) * 220.));
    light *= .9 + .1 * smoothstep(0., .12, min(min(where.x, 1. - where.x), min(where.y, 1. - where.y)));
  } else if (is == 1) {
    float r2 = dot(where, where), fall = exp(-r2 * 7.) * .34 + exp(-r2 * 34.) * .42;
    fall *= smoothstep(1., .55, r2);
    light = (LAMP * lit.x + COLD * lit.y * .75 + GAS * lit.z * .95 + FLAME * lit.w * .75) * fall;
  } else if (is == 2) {
    // What falls out of the window onto the grass.
    float spread = exp(-where.x * where.x * 2.6) * smoothstep(0., .14, where.y) * pow(1. - where.y, 1.5) * (1. - where.x * where.x);
    vec3 grass = texture(still, gl_FragCoord.xy / size).rgb;
    light = (LAMP * lit.x + COLD * lit.y * .35 + GAS * lit.z * .25 + FLAME * lit.w * .3) * spread * share * (.12 + 2.6 * dot(grass, vec3(.4)));
  } else if (is == 3) {
    float along = where.y, end = run.x - along;
    float body = 1. - where.x * where.x, broken = .5 + .5 * noise(vec2(along * .7 - now * 3.2, 1.));
    float glint = pow(noise(vec2(along * 1.9 - now * 5.5, float(house))), 5.) * 2.6 + pow(noise(vec2(along * .55 - now * 2.1, 7.)), 3.) * .9;
    float head = exp(-end * end * .5) * .5;
    light = vec3(.70, .84, 1.) * (.10 + .22 * broken * broken + glint * .55 + head) * body * run.y * smoothstep(0., .6, end) * smoothstep(0., 1.2, along);
  } else {
    light = (LAMP * lit.x + COLD * lit.y * .5 + GAS * lit.z * .3 + FLAME * lit.w * .35) * share;
  }
  shown = vec4(min(light, vec3(1)), 1);
}`

const COPY = `#version 300 es
precision highp float;
in vec2 uv; out vec4 shown;
uniform sampler2D quick, fine; uniform float sharp, now, dot_;
${NOISE}
void main() {
  vec4 still = mix(texture(quick, uv), texture(fine, uv), sharp);
  float twinkle = noise(gl_FragCoord.xy / dot_ / 7. + vec2(now * 1.9, now * 1.1));
  shown = vec4(still.rgb * mix(1., .55 + .8 * twinkle, still.a), 1);
}`

function compiled(gl, vertex, fragment) {
  const program = gl.createProgram()
  for (const [kind, text] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
    const shader = gl.createShader(kind)
    gl.shaderSource(shader, text)
    gl.compileShader(shader)
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS) && !gl.isContextLost()) throw new Error(gl.getShaderInfoLog(shader))
    gl.attachShader(program, shader)
  }
  gl.linkProgram(program)
  if (!gl.getProgramParameter(program, gl.LINK_STATUS) && !gl.isContextLost()) throw new Error(gl.getProgramInfoLog(program))
  const at = {}
  for (let i = 0; i < gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS); i++) {
    const { name } = gl.getActiveUniform(program, i)
    at[name.replace('[0]', '')] = gl.getUniformLocation(program, name)
  }
  return { program, at }
}

/** The lights, and the water, as triangles: a place, where on it, and which house's it is. */
function lights(place) {
  const numbers = new Numbers()
  const put = (at, u, v, house, is, share) => {
    const i = numbers.take(8), { data } = numbers
    data[i] = at[0]
    data[i + 1] = at[1]
    data[i + 2] = at[2]
    data[i + 3] = u
    data[i + 4] = v
    data[i + 5] = house
    data[i + 6] = is
    data[i + 7] = share
  }
  const square = (corners, house, is, share) => {
    const at = [[0, 0], [1, 0], [1, 1], [0, 1]]
    for (const i of [0, 1, 2, 0, 2, 3]) put(corners[i], at[i][0], at[i][1], house, is, share)
  }
  place.water.forEach((path, house) => {
    const wides = path.map((_, i) => {
      const way = sub(path[Math.min(i + 1, path.length - 1)], path[Math.max(i - 1, 0)])
      return add([0, 0, 0], unit(cross(way, [0, 0.6, 0.8])), 0.07 + 0.08 * noise(i * 0.3, house) ** 2 + 0.05 * spot2(i, house))
    })
    for (let i = 1; i < path.length; i++) {
      const a = wides[i - 1], b = wides[i]
      const corners = [[path[i - 1], a, 1, i - 1], [path[i - 1], a, -1, i - 1], [path[i], b, -1, i], [path[i], b, 1, i]]
      for (const j of [0, 1, 2, 0, 2, 3]) put(add(corners[j][0], corners[j][1], corners[j][2]), corners[j][2], corners[j][3] * 0.45, house, 3, 1)
    }
  })
  place.lights.forEach((light, house) => {
    // Light on the ground, bent to the ground.
    const across = 5, down = 6
    const spill = (i, j) => {
      const v = j / down, wide = (0.55 + 1.5 * v) * place.panes.wide * (i / across * 2 - 1)
      const at = add(add(light.middle, light.across, wide), light.normal, 0.9 + v * 6.2)
      return [[at[0], place.hill.on(at[0], at[2]) + 0.12, at[2]], i / across * 2 - 1, v]
    }
    for (let i = 0; i < across; i++) for (let j = 0; j < down; j++) {
      const corners = [spill(i, j), spill(i + 1, j), spill(i + 1, j + 1), spill(i, j + 1)]
      for (const k of [0, 1, 2, 0, 2, 3]) put(...corners[k], house, 2, 0.75)
    }
    square(light.corners, house, 0, 1)
    square(light.over, house, 4, 0.5)
  })
  place.lights.forEach((light, house) => {
    const at = [[-1, -1], [1, -1], [1, 1], [-1, 1]]
    for (const i of [0, 1, 2, 0, 2, 3]) put(light.middle, at[i][0], at[i][1], house, 1, place.panes.wide * 0.62)
  })
  return numbers.all
}

const SHADOW = 2048

function painter(gl) {
  const sky = compiled(gl, SKY_VERTEX, SKY.replace('CROSS_AT', '-.13, .155'))
  const paint = compiled(gl, VERTEX, PAINT), dark = compiled(gl, VERTEX, DEPTH)
  const glow = compiled(gl, GLOW_VERTEX, GLOW), copy = compiled(gl, SKY_VERTEX, COPY)
  const samples = Math.min(4, gl.getParameter(gl.MAX_SAMPLES))

  const texture = () => {
    const made = gl.createTexture()
    gl.bindTexture(gl.TEXTURE_2D, made)
    for (const side of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, side, gl.CLAMP_TO_EDGE)
    for (const far of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, far, gl.NEAREST)
    return made
  }
  const smoothed = made => {
    for (const far of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, far, gl.LINEAR)
    return made
  }
  const depthOnly = (width, height, compare) => {
    const made = texture(), frame = gl.createFramebuffer()
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.DEPTH_COMPONENT24, width, height, 0, gl.DEPTH_COMPONENT, gl.UNSIGNED_INT, null)
    if (compare) {
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE)
      smoothed(made)
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, frame)
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, made, 0)
    gl.drawBuffers([gl.NONE])
    gl.readBuffer(gl.NONE)
    return { texture: made, frame }
  }
  const use = (unit, made) => { gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, made) }

  const shadow = depthOnly(SHADOW, SHADOW, true)
  const view = smoothed(texture())
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, null)

  let place, solid, shining, moon
  /** Somewhere to paint quickly while the camera moves, and somewhere to take care once it's still. */
  const quick = {}, fine = {}
  const vertices = (data, parts) => {
    const array = gl.createVertexArray(), buffer = gl.createBuffer()
    gl.bindVertexArray(array)
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer)
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW)
    const stride = parts.reduce((a, b) => a + b)
    parts.reduce((offset, length, i) => {
      gl.enableVertexAttribArray(i)
      gl.vertexAttribPointer(i, length, gl.FLOAT, false, stride * 4, offset * 4)
      return offset + length
    }, 0)
    return { array, buffer, count: data.length / stride }
  }
  const drop = made => { if (made) { gl.deleteVertexArray(made.array); gl.deleteBuffer(made.buffer) } }

  /** New houses. */
  function furnish(next) {
    drop(solid)
    drop(shining)
    place = next
    solid = vertices(place.shape, [3, 3, 2, 3])
    shining = vertices(lights(place), [3, 2, 3])
    // The moon's own view of them, for the shadows.
    const wide = place.high * Math.max(place.aspect, 1) * 0.62 + 14, { view } = looking(add(place.aim, MOON, place.high * 2), place.aim)
    const flat = new Float32Array([1 / wide, 0, 0, 0, 0, 1 / wide, 0, 0, 0, 0, -1 / (place.high * 2), 0, 0, 0, -1, 1])
    moon = { matrix: times(flat, view), texel: 2 / SHADOW }
    gl.useProgram(dark.program)
    gl.bindFramebuffer(gl.FRAMEBUFFER, shadow.frame)
    gl.viewport(0, 0, SHADOW, SHADOW)
    gl.enable(gl.DEPTH_TEST)
    gl.clear(gl.DEPTH_BUFFER_BIT)
    gl.uniformMatrix4fv(dark.at.camera, false, moon.matrix)
    gl.uniformMatrix4fv(dark.at.moon, false, moon.matrix)
    gl.bindVertexArray(solid.array)
    gl.drawArrays(gl.TRIANGLES, 0, solid.count)
  }

  function resize(frames, width, height) {
    if (frames.width === width && frames.height === height) return
    if (frames.width) {
      gl.deleteTexture(frames.depth.texture)
      gl.deleteTexture(frames.picture)
      for (const frame of [frames.depth.frame, frames.many, frames.one]) gl.deleteFramebuffer(frame)
      for (const buffer of frames.buffers) gl.deleteRenderbuffer(buffer)
    }
    const depth = depthOnly(width, height, false), many = gl.createFramebuffer(), one = gl.createFramebuffer()
    gl.bindFramebuffer(gl.FRAMEBUFFER, many)
    const buffers = [[gl.RGBA8, gl.COLOR_ATTACHMENT0], [gl.DEPTH_COMPONENT24, gl.DEPTH_ATTACHMENT]].map(([format, part]) => {
      const buffer = gl.createRenderbuffer()
      gl.bindRenderbuffer(gl.RENDERBUFFER, buffer)
      gl.renderbufferStorageMultisample(gl.RENDERBUFFER, samples, format, width, height)
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, part, gl.RENDERBUFFER, buffer)
      return buffer
    })
    const picture = smoothed(texture())
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null)
    gl.bindFramebuffer(gl.FRAMEBUFFER, one)
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, picture, 0)
    Object.assign(frames, { width, height, depth, many, one, picture, buffers })
  }

  /** Everything the moon shows, from one place. */
  function still(camera, dot, width, height, careful) {
    const frames = careful ? fine : quick
    resize(frames, width, height)
    gl.viewport(0, 0, width, height)
    gl.enable(gl.DEPTH_TEST)
    gl.disable(gl.BLEND)
    gl.bindVertexArray(solid.array)

    gl.useProgram(dark.program)
    gl.bindFramebuffer(gl.FRAMEBUFFER, frames.depth.frame)
    gl.clear(gl.DEPTH_BUFFER_BIT)
    gl.uniformMatrix4fv(dark.at.camera, false, camera.matrix)
    gl.drawArrays(gl.TRIANGLES, 0, solid.count)

    gl.bindFramebuffer(gl.FRAMEBUFFER, frames.many)
    gl.clear(gl.DEPTH_BUFFER_BIT)
    gl.useProgram(paint.program)
    gl.uniformMatrix4fv(paint.at.camera, false, camera.matrix)
    gl.uniformMatrix4fv(paint.at.moon, false, moon.matrix)
    gl.uniform3fv(paint.at.eye, camera.eye)
    gl.uniform3fv(paint.at.back, camera.back)
    gl.uniform3fv(paint.at.toMoon, MOON)
    gl.uniform2f(paint.at.size, width, height)
    gl.uniform2f(paint.at.ranges, camera.near, camera.far)
    gl.uniform1f(paint.at.high, place.high)
    gl.uniform1f(paint.at.texel, moon.texel)
    gl.uniform1i(paint.at.fine, careful ? 1 : 0)
    use(0, shadow.texture)
    use(1, frames.depth.texture)
    gl.uniform1i(paint.at.shadows, 0)
    gl.uniform1i(paint.at.depths, 1)
    gl.drawArrays(gl.TRIANGLES, 0, solid.count)

    gl.useProgram(sky.program)
    gl.depthFunc(gl.LEQUAL)
    gl.uniform3fv(sky.at.right, camera.right)
    gl.uniform3fv(sky.at.up, camera.up)
    gl.uniform3fv(sky.at.back, camera.back)
    gl.uniform2f(sky.at.open, Math.tan(EYE / 2) * place.aspect, Math.tan(EYE / 2))
    gl.uniform1f(sky.at.dot_, 2 * Math.tan(EYE / 2) / height * Math.max(1.3, dot * 0.6))
    gl.drawArrays(gl.TRIANGLES, 0, 3)
    gl.depthFunc(gl.LESS)

    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, frames.many)
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, frames.one)
    gl.blitFramebuffer(0, 0, width, height, 0, 0, width, height, gl.COLOR_BUFFER_BIT, gl.NEAREST)
  }

  /** The still picture, coming into focus as `sharp` goes from 0 to 1, and whatever's lit. */
  function show(camera, { dot, width, height, sharp, now, houses, wet, mine, inside }) {
    const frames = sharp > 0 ? fine : quick
    gl.bindFramebuffer(gl.FRAMEBUFFER, null)
    gl.viewport(0, 0, width, height)
    gl.disable(gl.DEPTH_TEST)
    gl.disable(gl.BLEND)
    gl.useProgram(copy.program)
    use(0, (sharp < 1 ? quick : fine).picture)
    use(1, frames.picture)
    gl.uniform1i(copy.at.quick, 0)
    gl.uniform1i(copy.at.fine, 1)
    gl.uniform1f(copy.at.sharp, sharp)
    gl.uniform1f(copy.at.now, now % 1000)
    gl.uniform1f(copy.at.dot_, dot)
    gl.drawArrays(gl.TRIANGLES, 0, 3)

    gl.enable(gl.BLEND)
    gl.blendFuncSeparate(gl.ONE, gl.ONE_MINUS_SRC_COLOR, gl.ZERO, gl.ONE)
    gl.useProgram(glow.program)
    gl.bindVertexArray(shining.array)
    gl.uniformMatrix4fv(glow.at.camera, false, camera.matrix)
    gl.uniform2f(glow.at.size, width, height)
    gl.uniform4fv(glow.at.shows, houses)
    gl.uniform4fv(glow.at.wet, wet)
    gl.uniform1f(glow.at.now, now % 1000)
    gl.uniform1f(glow.at.dot_, dot)
    gl.uniform1f(glow.at.near, 0.6 * camera.near / (camera.away * camera.away))
    gl.uniform1i(glow.at.mine, mine)
    gl.uniform1f(glow.at.inside, 0)
    use(0, frames.picture)
    use(1, frames.depth.texture)
    gl.uniform1i(glow.at.depths, 1)
    use(2, view)
    gl.uniform1i(glow.at.view, 2)
    gl.uniform1i(glow.at.still, 0)
    gl.drawArrays(gl.TRIANGLES, 0, shining.count)
    if (inside > 0) {
      gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ZERO, gl.ONE)
      gl.uniform1f(glow.at.inside, inside)
      gl.drawArrays(gl.TRIANGLES, 0, shining.count)
    }
  }

  function look(canvas) {
    use(2, view)
    gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, canvas)
  }
  return { furnish, still, show, look }
}

export function hill(canvas) {
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, powerPreference: 'low-power' })
  if (!gl) throw new Error('This browser has no WebGL 2 to draw the hill with')
  let paints = painter(gl)
  /** Where everyone lives, for this many houses in a picture this shape. */
  let place
  let painted = ''
  let last, sharp = 0
  const wet = new Float32Array(MOST * 4), shows = new Float32Array(MOST * 4), running = new Float32Array(MOST)
  canvas.addEventListener('webglcontextlost', event => event.preventDefault())
  canvas.addEventListener('webglcontextrestored', () => { paints = painter(gl); place = null })

  function at(count) {
    // While it's hidden it has no shape of its own, but whatever holds it does.
    const box = canvas.clientWidth ? canvas : canvas.parentElement
    const aspect = clamp(box.clientWidth / Math.max(box.clientHeight, 1), 0.4, 3)
    if (place?.count !== count || Math.abs(place.aspect - aspect) > 0.004) {
      place = build(count, aspect)
      paints.furnish(place)
      painted = ''
    }
    return place
  }

  /** From filling the frame with one window, straight back to the whole hill. */
  function stand({ lights, panes, aim, far, high, aspect }, mine, out) {
    const { middle, normal } = lights[mine], open = Math.tan(EYE / 2)
    const close = Math.min(panes.high / 2 / open, panes.wide / 2 / open / aspect)
    const away = close * (far / close) ** out, t = smooth(out)
    const back = unit([mix(normal[0], 0, t), mix(normal[1], Math.sin(TILT), t), mix(normal[2], Math.cos(TILT), t)])
    const target = add(middle, sub(aim, middle), t * away / far)
    const camera = looking(add(target, back, away), target), near = Math.max(0.5, away * 0.35), end = away + high * 3
    return { ...camera, near, far: end, away, matrix: times(lens(aspect, near, end), camera.view) }
  }

  /** Whatever's been running since the light went is on its way down the hill. */
  function flow(houses, passed) {
    houses.forEach(({ light, tap }, i) => {
      running[i] = tap > 0 ? running[i] + passed : 0
      const loose = tap > 0 && (light < 0.05 || running[i] > 5)
      if (loose) wet[i * 4 + 1] = Math.min(1, wet[i * 4 + 1] + passed * 2)
      else wet[i * 4 + 1] = Math.max(0, wet[i * 4 + 1] - passed * 0.7)
      wet[i * 4] = wet[i * 4 + 1] > 0 ? wet[i * 4] + (loose ? passed * 5.5 : 0) : 0
    })
  }

  return {
    draw({ houses, mine, out, now, inside = null }) {
      if (gl.isContextLost() || houses.length === 0) return
      const dot = Math.min(devicePixelRatio || 1, 3, Math.sqrt(2.6e6 / Math.max(canvas.clientWidth * canvas.clientHeight, 1)))
      const width = Math.round(canvas.clientWidth * dot), height = Math.round(canvas.clientHeight * dot)
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width
        canvas.height = height
        painted = ''
      }
      const here = at(houses.length), camera = stand(here, mine, clamp(out))
      const passed = last === undefined ? 0 : clamp(now - last, 0, 0.1)
      last = now
      flow(houses, passed)
      houses.forEach(({ light, fridge, ring, match }, i) => shows.set([light, fridge, ring, match], i * 4))
      const whole = out >= 1, from = whole ? 'whole' : `${mine} ${out}`
      if (painted !== from) {
        // On a phone there isn't time to paint every dot while the camera's moving, and nobody could see them.
        const rough = whole ? 1 : Math.min(1, 1.7 / dot)
        paints.still(camera, dot * rough, Math.round(width * rough), Math.round(height * rough), whole)
        sharp = whole && painted === '' ? 1 : 0
        painted = from
      }
      if (whole) sharp = Math.min(1, sharp + 0.04 + passed * 2)
      const looks = inside ? 1 - smooth((out - 0.06) / 0.3) : 0
      if (looks > 0) paints.look(inside)
      paints.show(camera, { dot, width, height, sharp, now, houses: shows, wet, mine, inside: looks })
    },

    /** The house by a point in the picture, or -1. */
    at(x, y, count) {
      const { lights, matrix, aspect } = at(count), wide = canvas.clientWidth || 390
      let best = -1, near = Math.max(26, wide * 0.045)
      lights.forEach(({ middle }, i) => {
        const [u, v] = seen(matrix, middle), off = Math.hypot(u - x, (v - y) / aspect) * wide
        if (off < near) [best, near] = [i, off]
      })
      return best
    },

    /** Where a house's window is in the picture, as left, top, right and bottom. */
    spot(index, count) {
      const { lights, matrix } = at(count), corners = lights[index].corners.map(corner => seen(matrix, corner))
      const xs = corners.map(([x]) => x), ys = corners.map(([, y]) => y)
      return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)]
    },
  }
}
