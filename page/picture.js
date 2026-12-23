// Draws the kitchen from a plain description of it. Every light was painted alone, and they're added up here.
import { layout } from './kitchen/layout.js'

/** The pictures `images` has to hold, by name: `kitchen/NAME.webp`. */
export const names = ['moon', 'lamp', 'ring', 'fridge', 'match', 'door_moon', 'door_lamp', 'door_fridge', 'small_moon', 'small_lamp', 'small_fridge', 'small_ring']

const LIGHTS = ['moon', 'lamp', 'fridge', 'ring', 'match']
const STRENGTH = { moon: 0.022, lamp: 1, fridge: 0.62, ring: 0.6, match: 0.35 }
const GLARE = { moon: 1, lamp: 1, fridge: 1.3, ring: 2.4, match: 4.5 } // how much more it fills the eye than the room
const SMALL = ['lever', 'water', 'fuse', 'knob']

const { parts, marks, frames, cells, scales, lit, brightness, spills } = layout
export const places = layout.places

const clamp = (x, low = 0, high = 1) => Math.min(high, Math.max(low, x))
const mix = (a, b, t) => a + (b - a) * t

const vertex = `#version 300 es
in vec2 corner; out vec2 uv; uniform vec4 crop;
void main() { uv = crop.xy + crop.zw * vec2(corner.x, 1. - corner.y); gl_Position = vec4(corner * 2. - 1., 0, 1); }`

const point = ([x, y]) => `vec2(${number(x)}, ${number(y)})`
const number = x => x.toExponential(5)
const four = v => `vec4(${v.map(number).join(', ')})`

const fragment = `#version 300 es
precision highp float;
in vec2 uv; out vec4 shown;
uniform sampler2D ${names.join(', ')};
uniform float moonlight, lamplight, fridgelight, ringlight, matchlight, matchAt;
uniform vec3 spill;                 // which two spills of the fridge, and how far between
uniform vec3 door;                  // which two frames, and how far between
uniform float ajar;
uniform vec3 small[4];
uniform float flow, level, flame, steam, now, exposure, pixel;
uniform vec3 byTap, byHob, bySteam;
uniform vec4 stick;                 // the match's head, and how lit it is

const float ASPECT = ${number(1200 / 1080)};
const vec4 doorBox = ${four(parts.door)};
const vec4 smallBox[4] = vec4[4](${SMALL.map(name => four(parts[name])).join(', ')});
const vec4 doorCell = ${four(cells.door)};       // first cell's corner, and the step to the next
const float doorColumns = ${number(cells.doorColumns)};
const vec2 doorSize = ${point(cells.doorSize)};
const vec4 smallCell[4] = vec4[4](${SMALL.map(name => four(cells[name])).join(', ')});  // corner, and size

float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
float clouds(vec2 p) { return .5 * noise(p) + .25 * noise(p * 2.03 + 7.) + .125 * noise(p * 4.1 + 3.) + .0625 * noise(p * 8.2); }

// Kept as a logarithm (pack.py), and shaken by less than a step of it, so that no step shows.
float grain;
vec3 open(vec4 kept, vec2 scale) { return scale.x * (exp(max(kept.rgb + grain, 0.) * scale.y) - 1.); }

float inside(vec4 box) {
  vec2 near = min(uv - box.xy, box.zw - uv) * vec2(1., 1. / ASPECT);
  return smoothstep(0., .005, min(near.x, near.y));
}
vec2 doorAt(vec2 at, float frame) {
  vec2 cell = vec2(mod(frame, doorColumns), floor(frame / doorColumns));
  vec2 within = clamp((at - doorBox.xy) / (doorBox.zw - doorBox.xy), .003, .997);
  return doorCell.xy + cell * doorCell.zw + within * doorSize;
}
vec2 smallAt(vec2 at, int part, float frame) {
  vec4 box = smallBox[part], cell = smallCell[part];
  vec2 within = clamp((at - box.xy) / (box.zw - box.xy), .012, .988);
  return cell.xy + vec2(frame * cell.z, 0) + within * cell.zw;
}

const vec2 burner = ${point(marks.ring)};
const float across = ${number(marks.ring_across)}, down = ${number(marks.ring_down)}, tall = ${number(marks.flame)};
const vec2 panAt = ${point(marks.pan)};
const float panAcross = ${number(marks.pan_across)}, panDown = ${number(marks.pan_down)};
vec3 room(vec2 at) {
  vec3 byMoon = open(texture(moon, at), ${point(scales.moon)});
  vec3 byLamp = open(texture(lamp, at), ${point(scales.lamp)});
  vec3 byRing = open(texture(ring, at), ${point(scales.ring)});
  vec3 byMatch = mix(open(texture(match, at * vec2(.5, 1.)), ${point(scales.match)}), open(texture(match, at * vec2(.5, 1.) + vec2(.5, 0)), ${point(scales.match)}), matchAt);
  vec2 quarter = clamp(at, .002, .998) * .5;
  vec3 byFridge = mix(
    open(texture(fridge, quarter + .5 * vec2(mod(spill.x, 2.), floor(spill.x / 2.))), ${point(scales.fridge)}),
    open(texture(fridge, quarter + .5 * vec2(mod(spill.y, 2.), floor(spill.y / 2.))), ${point(scales.fridge)}), spill.z);

  float hung = inside(doorBox);
  if (hung > 0.) {
    vec2 a = doorAt(at, door.x), b = doorAt(at, door.y);
    byMoon = mix(byMoon, mix(open(texture(door_moon, a), ${point(scales.door_moon)}), open(texture(door_moon, b), ${point(scales.door_moon)}), door.z), hung);
    byLamp = mix(byLamp, mix(open(texture(door_lamp, a), ${point(scales.door_lamp)}), open(texture(door_lamp, b), ${point(scales.door_lamp)}), door.z), hung);
    byFridge = mix(byFridge, mix(open(texture(door_fridge, a), ${point(scales.door_fridge)}), open(texture(door_fridge, b), ${point(scales.door_fridge)}), door.z), hung);
    byRing = mix(byRing, open(texture(door_moon, doorAt(at, ${number(frames.door)})), ${point(scales.door_moon)}), hung * ajar);
  }
  for (int i = 0; i < 4; i++) {
    float here = inside(smallBox[i]);
    if (here > 0.) {
      vec2 a = smallAt(at, i, small[i].x), b = smallAt(at, i, small[i].y);
      byMoon = mix(byMoon, mix(open(texture(small_moon, a), ${point(scales.small_moon)}), open(texture(small_moon, b), ${point(scales.small_moon)}), small[i].z), here);
      byLamp = mix(byLamp, mix(open(texture(small_lamp, a), ${point(scales.small_lamp)}), open(texture(small_lamp, b), ${point(scales.small_lamp)}), small[i].z), here);
      byFridge = mix(byFridge, mix(open(texture(small_fridge, a), ${point(scales.small_fridge)}), open(texture(small_fridge, b), ${point(scales.small_fridge)}), small[i].z), here);
      byRing = mix(byRing, mix(open(texture(small_ring, a), ${point(scales.small_ring)}), open(texture(small_ring, b), ${point(scales.small_ring)}), small[i].z), here);
    }
  }
  // By their own light the flames would be lost against the hob.
  vec2 near = (at - vec2(burner.x, .5 * (burner.y + panAt.y + panDown))) / vec2(across * 1.9, .5 * (burner.y - panAt.y) + down * 1.5);
  byRing *= 1. - .93 * exp(-pow(dot(near, near), 2.));
  return byMoon * moonlight + byLamp * lamplight + byFridge * fridgelight + byRing * ringlight + byMatch * matchlight;
}

const vec2 spout = ${point(marks.spout)}, kettleLow = ${point(marks.kettle_low)}, kettleHigh = ${point(marks.kettle_high)};
const float streamWidth = ${number(marks.stream)}, kettleLip = ${number(marks.kettle_lip)}, kettleNeck = ${number(marks.kettle_neck)};
void water(inout vec3 light) {
  float bottom = mix(kettleLow.y, kettleHigh.y, level), fall = (uv.y - spout.y) / (bottom - spout.y);
  if (fall < 0. || fall > 1.03 || abs(uv.x - spout.x) > .03) return;
  float wide = streamWidth * mix(.35, 1., flow) * (1. - .28 * fall);
  float sway = (noise(vec2(uv.y * 30. - now * 7., 2.)) - .5) * .0016 * fall;
  float d = (uv.x - spout.x - sway) / wide;
  // The window's behind it, so in the dark it's the brightest thing there.
  vec3 shine = byTap + moonlight * vec3(.036, .05, .066);
  float body = smoothstep(1., .72, abs(d)) * smoothstep(.02, .16, flow) * smoothstep(0., .03, fall) * smoothstep(1.03, .99, fall);
  // The last of it comes in drops.
  float beads = smoothstep(.45, .7, noise(vec2(3., uv.y * 34. - now * 13.)));
  body *= mix(beads, 1., smoothstep(.12, .4, flow));
  // It goes in behind the kettle's collar.
  body *= 1. - smoothstep(kettleLip - .001, kettleLip, uv.y) * smoothstep(kettleNeck + .001, kettleNeck, uv.y);
  if (body > 0.) {
    vec3 behind = room(uv + vec2(d * abs(d) * -.016, .004)) * .78;
    float threads = noise(vec2(d * 3.2 + 9., uv.y * 26. - now * 11.));
    float glint = pow(max(0., 1. - abs(d + .42) * 2.6), 2.) * (.55 + .9 * threads) + pow(max(0., 1. - abs(d - .55) * 4.), 2.) * .5 * threads;
    light = mix(light, behind + shine * (.25 + 2.4 * glint), body);
  }
  // Where it lands it breaks white.
  vec2 land = vec2(uv.x - spout.x, (uv.y - bottom) * 1.6) / streamWidth;
  float foam = exp(-dot(land, land) * .22) * (.35 + .9 * noise(vec2(uv.x * 420., uv.y * 420. - now * 16.)));
  light += shine * foam * .9 * smoothstep(.1, .6, flow);
}

vec3 crown() {
  vec2 from = (uv - burner) / vec2(across, 1.);
  if (flame <= 0. || abs(from.x) > 1.7 || from.y > down * 1.8 || from.y < -down - tall * 1.6) return vec3(0);
  vec3 light = vec3(0);
  for (int i = 0; i < 14; i++) {
    float turn = (float(i) + .5) / 14., a = turn * 6.28318;
    float caught = smoothstep(turn * .8, turn * .8 + .2, flame);   // it lights round the ring
    if (caught <= 0.) continue;
    float alive = noise(vec2(float(i) * 3.7, now * 7.)), high = tall * caught * (.52 + .22 * alive);
    float t = (sin(a) * down + burner.y - uv.y) / high;
    if (t <= 0. || t >= 1.) continue;
    float x = abs(from.x - cos(a) * (1. + .34 * t * t) - (noise(vec2(float(i), now * 4.)) - .5) * .10 * t);
    float tongue = .30 * pow(t, .35) * pow(1. - t, .8) * 1.6, heart = .16 * pow(t, .3) * max(0., 1. - t * 1.9);
    float far = .7 + .3 * sin(a);
    light += far * caught * (vec3(.04, .15, 1.) * smoothstep(1., .1, x / tongue) * .8 + vec3(.22, .62, 1.) * smoothstep(1., .5, x / max(heart, 1e-4)) + vec3(.55, .18, .5) * smoothstep(1., 0., x / tongue) * smoothstep(.5, .95, t) * .35);
  }
  // The pan stands in front of what's behind its rim.
  float side = clamp((uv.x - panAt.x) / panAcross, -1., 1.);
  return light * smoothstep(-.001, .002, uv.y - panAt.y - panDown * sqrt(1. - side * side));
}

const vec2 soupAt = ${point(marks.soup)};
const float soupWide = ${number(marks.soup_across)};
void breath(inout vec3 light) {
  float up = (soupAt.y - uv.y) / .30, wander = (noise(vec2(up * 2.4 - now * .32, 5.)) - .5) * .9 * up;
  float side = (uv.x - soupAt.x) / soupWide - wander;
  if (steam <= 0. || up < -.05 || up > 1. || abs(side) > 1.4) return;
  float wisps = clouds(vec2(side * 1.7 + 3., up * 3.6 - now * .55));
  wisps = smoothstep(.40, .78, wisps + .16 * noise(vec2(side * 3., up * 7. - now * .9)));
  float shape = smoothstep(-.05, .12, up) * smoothstep(1., .25, up) * exp(-side * side * mix(3.2, 1.3, up));
  light = mix(light, bySteam * mix(1., .5, up), clamp(wisps * shape * steam * .34, 0., 1.));
}

vec4 struck() {
  if (stick.z <= 0.) return vec4(0);
  vec2 p = (uv - stick.xy) * vec2(1., 1. / ASPECT);
  float t = -p.y / (.054 * (.9 + .2 * noise(vec2(now * 6., 8.)))) + .12;       // up the flame
  float halo = .00032 / (dot(p, p) + .0004);
  vec3 light = vec3(1., .42, .10) * halo * .30;
  if (t <= 0. || t >= 1.) return vec4(stick.z * light, 0);
  float x = abs(p.x - (noise(vec2(now * 5., 1.)) - .5) * .012 * t * t) / (.0108 * pow(t, .5) * pow(1. - t, .75) * 1.9);
  float body = smoothstep(1., .5, x), heart = smoothstep(.8, 0., x) * smoothstep(.95, .35, t), root = smoothstep(.32, .10, t);
  light += body * mix(vec3(2.2, .85, .16), vec3(3., 2.1, .95), heart) * (1. - .8 * root) + body * root * vec3(.12, .25, .9);
  return stick.z * vec4(light, body * .85);
}
float splinter() {
  if (stick.w <= 0.) return 0.;
  vec2 p = (uv - stick.xy) * vec2(1., 1. / ASPECT), along = normalize(vec2(-.62, .78));
  float t = clamp(dot(p, along) / .042, 0., 1.);
  return stick.w * smoothstep(.0021, .0013, length(p - along * t * .042));
}

vec3 film(vec3 x) { return min(x * (1. + x / 80.) / (1. + x), 1.); }

const vec2 globe = ${point(marks.lamp)};
void main() {
  grain = (hash(gl_FragCoord.xy + fract(now) * 61.) - .5) / 200.;
  vec3 light = room(uv);
  if (flow > .02) water(light);
  breath(light);
  light = mix(light, vec3(.55, .36, .16) * (byHob + stick.z * .25), splinter());

  // What's bright spreads a little in the eye. A flame is looked at, so the eye half gets used to it.
  vec2 toLamp = (uv - globe) * vec2(1., 1. / ASPECT), toRing = (uv - burner) * vec2(1., 1. / ASPECT);
  light += lamplight * vec3(1., .60, .27) * (.00022 / (dot(toLamp, toLamp) + .004));
  vec4 match = struck();
  light *= 1. - match.a;
  vec3 flames = crown() * .8 + match.rgb + ringlight * vec3(.06, .20, 1.) * (.0002 / (dot(toRing, toRing) + .003));

  light = light * exposure + flames * pow(exposure, .3);
  vec2 rim = (uv - .5) * vec2(1., .92);
  light *= 1. - .62 * smoothstep(.16, .62, dot(rim, rim) * 1.5);
  float strongest = max(max(light.r, light.g), light.b);
  vec3 seen = mix(light * (film(vec3(strongest)).x / max(strongest, 1e-5)), film(light), .22);
  seen = pow(clamp(seen, 0., 1.), vec3(1. / 2.2));
  seen = mix(seen, seen * seen * (3. - 2. * seen), .34);
  seen += (hash(gl_FragCoord.xy + fract(now) * 61.) + hash(gl_FragCoord.yx + 17.3 + fract(now) * 37.) - 1.) / 210.;
  shown = vec4(seen, 1);
}`

/** Which two of a part's frames `x` in 0..1 lies between. Things that swing go frame by frame; water rises. */
function between(x, count, crisp) {
  const at = clamp(x) * (count - 1)
  const first = Math.min(Math.floor(at), count - 2)
  const part = at - first
  return [first, first + 1, crisp ? clamp((part - 0.3) / 0.4) : part]
}

function program(gl) {
  const made = gl.createProgram()
  for (const [kind, text] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
    const shader = gl.createShader(kind)
    gl.shaderSource(shader, text)
    gl.compileShader(shader)
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS) && !gl.isContextLost()) throw new Error(gl.getShaderInfoLog(shader))
    gl.attachShader(made, shader)
  }
  gl.linkProgram(made)
  if (!gl.getProgramParameter(made, gl.LINK_STATUS) && !gl.isContextLost()) throw new Error(gl.getProgramInfoLog(made))
  return made
}

function prepare(gl, images) {
  const made = program(gl)
  gl.useProgram(made)
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer())
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW)
  const corner = gl.getAttribLocation(made, 'corner')
  gl.enableVertexAttribArray(corner)
  gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0)
  gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE)
  names.forEach((name, unit) => {
    gl.activeTexture(gl.TEXTURE0 + unit)
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture())
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, gl.RGB, gl.UNSIGNED_BYTE, images[name])
    const whole = name === 'moon' || name === 'lamp' || name === 'ring'
    if (whole) gl.generateMipmap(gl.TEXTURE_2D)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, whole ? gl.LINEAR_MIPMAP_LINEAR : gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    gl.uniform1i(gl.getUniformLocation(made, name), unit)
  })
  const at = {}
  for (let i = 0; i < gl.getProgramParameter(made, gl.ACTIVE_UNIFORMS); i++) {
    const { name } = gl.getActiveUniform(made, i)
    at[name.replace('[0]', '')] = gl.getUniformLocation(made, name)
  }
  return at
}

export async function picture(canvas, images) {
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, powerPreference: 'low-power' })
  if (!gl) throw new Error('This browser has no WebGL 2 to draw the kitchen with')
  let at = prepare(gl, images)
  canvas.addEventListener('webglcontextlost', event => event.preventDefault())
  canvas.addEventListener('webglcontextrestored', () => {
    at = prepare(gl, images)
    if (shown) draw(shown)
  })

  let eye // how wide the eye is open, as the log of the exposure
  let last
  let shown // the state last asked for

  /** The frame fills the canvas, and loses its edges when the canvas is another shape. */
  function crop() {
    const shape = canvas.width / canvas.height / (10 / 9)
    const wide = Math.min(1, shape), high = Math.min(1, 1 / shape)
    return [(1 - wide) / 2, (1 - high) / 2, wide, high]
  }

  function draw(state) {
    shown = state
    if (gl.isContextLost()) return
    const scale = Math.min(devicePixelRatio || 1, 1400 / Math.max(canvas.clientWidth, 1))
    const width = Math.round(canvas.clientWidth * scale), height = Math.round(canvas.clientHeight * scale)
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width
      canvas.height = height
    }
    const { now } = state
    const waver = Math.sin(now * 23) * 0.5 + Math.sin(now * 37.3 + 1) * 0.3 + Math.sin(now * 11.7 + 2) * 0.4
    const open = clamp((state.fridge - 0.015) / 0.06) // the switch in the door frame
    const strength = {
      moon: STRENGTH.moon,
      lamp: STRENGTH.lamp * state.light * state.power,
      fridge: STRENGTH.fridge * open * state.power,
      ring: STRENGTH.ring * state.ring * (1 + 0.05 * waver),
      match: STRENGTH.match * (state.match?.lit ?? 0) * (1 + 0.12 * waver),
    }

    // The eye sees by how bright the room is, quick to shut against light and slow to open in the dark.
    const bright = LIGHTS.reduce((sum, light) => sum + strength[light] * brightness[light] * GLARE[light], 0)
    const wanted = Math.log(0.24 / Math.pow(bright + 0.00025, 0.924))
    const passed = last === undefined ? Infinity : clamp(now - last, 0, 1)
    last = now
    eye = passed === Infinity ? wanted : wanted + (eye - wanted) * Math.exp(-passed / (wanted > eye ? 1.1 : 0.22))

    const sum = (place, share = {}) => [0, 1, 2].map(i => LIGHTS.reduce((total, light) => total + (share[light] ?? 1) * strength[light] * lit[place][light][i], 0))
    const spillAt = spills.findIndex(spill => spill >= state.fridge)
    const spill = spillAt <= 0 ? [0, 0, 0] : [spillAt - 1, spillAt, (state.fridge - spills[spillAt - 1]) / (spills[spillAt] - spills[spillAt - 1])]
    const dim = Math.min(1, state.fridge / spills[0])

    gl.viewport(0, 0, width, height)
    gl.uniform4fv(at.crop, crop())
    gl.uniform1f(at.moonlight, strength.moon)
    gl.uniform1f(at.lamplight, strength.lamp)
    gl.uniform1f(at.fridgelight, strength.fridge * dim)
    gl.uniform1f(at.ringlight, strength.ring)
    gl.uniform1f(at.matchlight, strength.match)
    gl.uniform1f(at.matchAt, state.match?.at ?? 0)
    gl.uniform3fv(at.spill, spill)
    gl.uniform1f(at.ajar, clamp(state.fridge * 1.6))
    gl.uniform3fv(at.door, between(state.fridge, frames.door, true))
    gl.uniform3fv(at.small, [
      ...between(state.tap, frames.lever, true),
      ...between(state.water, frames.water, false),
      ...between(1 - state.fuse, frames.fuse, true),
      ...between(state.ring > 0 ? 1 : 0, frames.knob, true),
    ])
    gl.uniform1f(at.flow, state.tap)
    gl.uniform1f(at.level, state.water)
    gl.uniform1f(at.flame, state.ring)
    gl.uniform1f(at.steam, state.soup)
    gl.uniform1f(at.now, now % 1000)
    gl.uniform1f(at.exposure, Math.exp(eye))
    gl.uniform3fv(at.byTap, sum('tap'))
    gl.uniform3fv(at.byHob, sum('hob'))
    gl.uniform3fv(at.bySteam, sum('hob', { lamp: 2.2, moon: 1.6, ring: 0.3 }))
    const match = state.match
    const [x0, y0] = marks.match_from, [x1, y1] = marks.match_to
    gl.uniform4fv(at.stick, match ? [mix(x0, x1, match.at), mix(y0, y1, match.at) - 0.05 * Math.sin(Math.PI * match.at), match.lit * (1 + 0.1 * waver), 1] : [0, 0, 0, 0])
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
  }

  return { draw, places }
}
