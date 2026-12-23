// Draws the kitchen from a plain description of it. Every light was painted alone, and they're added up here.
import { layout } from './kitchen/layout.js'

/** The pictures `images` has to hold, by name: `kitchen/NAME.webp`. */
export const names = ['moon', 'lamp', 'ring', 'fridge', 'match', 'door_moon', 'door_lamp', 'door_fridge', 'small_moon', 'small_lamp', 'small_fridge', 'small_ring']

const LIGHTS = ['moon', 'lamp', 'fridge', 'ring', 'match']
const STRENGTH = { moon: 0.022, lamp: 1, fridge: 0.62, ring: 0.85, match: 0.35 }
const SMALL = ['lever', 'water', 'fuse', 'knob']

const { parts, marks, frames, cells, scales, lit, brightness, spills } = layout
export const places = layout.places

const clamp = (x, low = 0, high = 1) => Math.min(high, Math.max(low, x))
const mix = (a, b, t) => a + (b - a) * t

const vertex = `#version 300 es
in vec2 corner; out vec2 uv; uniform vec4 crop;
void main() { uv = crop.xy + crop.zw * vec2(corner.x, 1. - corner.y); gl_Position = vec4(corner * 2. - 1., 0, 1); }`

const point = ([x, y]) => `vec2(${x.toFixed(5)}, ${y.toFixed(5)})`
const number = x => x.toFixed(5)
const four = v => `vec4(${v.map(number).join(', ')})`

const fragment = `#version 300 es
precision highp float;
in vec2 uv; out vec4 shown;
uniform sampler2D ${names.join(', ')};
uniform float moonlight, lamplight, fridgelight, ringlight, matchlight, matchAt;
uniform vec3 spill;                 // which two spills of the fridge, and how far between
uniform vec3 door;                  // which two frames, and how far between
uniform vec3 small[4];
uniform float flow, level, flame, steam, now, exposure, pixel;
uniform vec3 byTap, byHob;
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

// Kept as (x / (x + s)) ^ (1 / 2.4), which spends its bits on the dark and never runs out at the top.
vec3 open(vec4 kept, float s) { vec3 t = min(pow(kept.rgb, vec3(2.4)), vec3(.985)); return s * t / (1. - t); }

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

vec3 room(vec2 at) {
  vec3 byMoon = open(texture(moon, at), ${number(scales.moon)});
  vec3 byLamp = open(texture(lamp, at), ${number(scales.lamp)});
  vec3 byRing = open(texture(ring, at), ${number(scales.ring)});
  vec3 byMatch = mix(open(texture(match, at * vec2(.5, 1.)), ${number(scales.match)}), open(texture(match, at * vec2(.5, 1.) + vec2(.5, 0)), ${number(scales.match)}), matchAt);
  vec2 quarter = clamp(at, .002, .998) * .5;
  vec3 byFridge = mix(
    open(texture(fridge, quarter + .5 * vec2(mod(spill.x, 2.), floor(spill.x / 2.))), ${number(scales.fridge)}),
    open(texture(fridge, quarter + .5 * vec2(mod(spill.y, 2.), floor(spill.y / 2.))), ${number(scales.fridge)}), spill.z);

  float hung = inside(doorBox);
  if (hung > 0.) {
    vec2 a = doorAt(at, door.x), b = doorAt(at, door.y);
    byMoon = mix(byMoon, mix(open(texture(door_moon, a), ${number(scales.door_moon)}), open(texture(door_moon, b), ${number(scales.door_moon)}), door.z), hung);
    byLamp = mix(byLamp, mix(open(texture(door_lamp, a), ${number(scales.door_lamp)}), open(texture(door_lamp, b), ${number(scales.door_lamp)}), door.z), hung);
    byFridge = mix(byFridge, mix(open(texture(door_fridge, a), ${number(scales.door_fridge)}), open(texture(door_fridge, b), ${number(scales.door_fridge)}), door.z), hung);
    float shut = 1. - hung * min(1., door.x + door.z);
    byRing *= shut; byMatch *= shut;
  }
  for (int i = 0; i < 4; i++) {
    float here = inside(smallBox[i]);
    if (here > 0.) {
      vec2 a = smallAt(at, i, small[i].x), b = smallAt(at, i, small[i].y);
      byMoon = mix(byMoon, mix(open(texture(small_moon, a), ${number(scales.small_moon)}), open(texture(small_moon, b), ${number(scales.small_moon)}), small[i].z), here);
      byLamp = mix(byLamp, mix(open(texture(small_lamp, a), ${number(scales.small_lamp)}), open(texture(small_lamp, b), ${number(scales.small_lamp)}), small[i].z), here);
      byFridge = mix(byFridge, mix(open(texture(small_fridge, a), ${number(scales.small_fridge)}), open(texture(small_fridge, b), ${number(scales.small_fridge)}), small[i].z), here);
      byRing = mix(byRing, mix(open(texture(small_ring, a), ${number(scales.small_ring)}), open(texture(small_ring, b), ${number(scales.small_ring)}), small[i].z), here);
    }
  }
  return byMoon * moonlight + byLamp * lamplight + byFridge * fridgelight + byRing * ringlight + byMatch * matchlight;
}

const vec2 spout = ${point(marks.spout)}, kettleLow = ${point(marks.kettle_low)}, kettleHigh = ${point(marks.kettle_high)};
const float streamWidth = ${number(marks.stream)};
void water(inout vec3 light) {
  float bottom = mix(kettleLow.y, kettleHigh.y, level), fall = (uv.y - spout.y) / (bottom - spout.y);
  if (fall < 0. || fall > 1.03 || abs(uv.x - spout.x) > .03) return;
  float wide = streamWidth * mix(.35, 1., flow) * (1. - .28 * fall);
  float sway = (noise(vec2(uv.y * 30. - now * 7., 2.)) - .5) * .0016 * fall;
  float d = (uv.x - spout.x - sway) / wide;
  float body = smoothstep(1., .72, abs(d)) * smoothstep(.02, .16, flow) * smoothstep(1.03, .99, fall);
  // The last of it comes in drops.
  float beads = smoothstep(.45, .7, noise(vec2(3., uv.y * 34. - now * 13.)));
  body *= mix(beads, 1., smoothstep(.12, .4, flow));
  if (body > 0.) {
    vec3 behind = room(uv + vec2(d * abs(d) * -.016, .004)) * .78;
    float threads = noise(vec2(d * 3.2 + 9., uv.y * 26. - now * 11.));
    float glint = pow(max(0., 1. - abs(d + .42) * 2.6), 2.) * (.55 + .9 * threads) + pow(max(0., 1. - abs(d - .55) * 4.), 2.) * .5 * threads;
    light = mix(light, behind + byTap * (.12 + 1.15 * glint), body);
  }
  // Where it lands it breaks white.
  vec2 land = vec2(uv.x - spout.x, (uv.y - bottom) * 1.6) / streamWidth;
  float foam = exp(-dot(land, land) * .22) * (.35 + .9 * noise(vec2(uv.x * 420., uv.y * 420. - now * 16.)));
  light += byTap * foam * .55 * smoothstep(.1, .6, flow);
}

const vec2 burner = ${point(marks.ring)};
const float across = ${number(marks.ring_across)}, down = ${number(marks.ring_down)}, tall = ${number(marks.flame)};
vec3 crown() {
  vec2 from = (uv - burner) / vec2(across, 1.);
  if (flame <= 0. || abs(from.x) > 1.7 || from.y > down * 1.8 || from.y < -down - tall * 1.6) return vec3(0);
  vec3 light = vec3(0);
  for (int i = 0; i < 22; i++) {
    float turn = float(i) / 22., a = turn * 6.28318;
    float caught = smoothstep(turn * .8, turn * .8 + .2, flame);
    vec2 root = vec2(cos(a), sin(a) * down);
    float alive = .78 + .4 * noise(vec2(float(i) * 3.7, now * 8.));
    float high = tall * alive * caught * mix(.8, 1.05, .5 + .5 * sin(a));
    float t = (root.y - (uv.y - burner.y)) / max(high, 1e-5);
    if (t < -.12 || t > 1.1) continue;
    float lean = cos(a) * .16 * t * t + (noise(vec2(float(i), now * 5.)) - .5) * .05 * t;
    float x = (from.x - root.x - lean) / (.105 * (1. - .72 * clamp(t, 0., 1.)) * (.8 + .2 * alive));
    float edge = exp(-x * x * 1.5) * smoothstep(-.12, .06, t) * smoothstep(1.1, .35, t);
    float core = exp(-x * x * 7.) * smoothstep(-.05, .1, t) * smoothstep(.62, .1, t);
    light += caught * (vec3(.05, .20, 1.) * edge * 1.25 + vec3(.30, .72, 1.) * core * 1.3 + vec3(1., .38, .08) * edge * smoothstep(.62, 1., t) * .20);
  }
  return light;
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
  light = mix(light, byHob * 1.5, clamp(wisps * shape * steam * .55, 0., 1.));
}

vec3 struck() {
  if (stick.z <= 0.) return vec3(0);
  vec2 p = (uv - stick.xy) * vec2(1., 1. / ASPECT);
  float dance = (noise(vec2(now * 7., 1.)) - .5) * .3;
  float t = -p.y / .034;                                  // up the flame
  float x = (p.x - dance * .012 * max(t, 0.)) / (.0062 * (1. - .75 * clamp(t, 0., 1.)));
  float body = exp(-x * x) * smoothstep(-.22, .05, t) * smoothstep(1.05, .3, t);
  float halo = .00030 / (dot(p, p) + .00035);
  return stick.z * (vec3(1.3, .62, .16) * body * 2.6 + vec3(1., .42, .10) * halo * .34);
}
float splinter() {
  if (stick.w <= 0.) return 0.;
  vec2 p = (uv - stick.xy) * vec2(1., 1. / ASPECT), along = normalize(vec2(-.62, .78));
  float t = clamp(dot(p, along) / .042, 0., 1.);
  return stick.w * smoothstep(.0021, .0013, length(p - along * t * .042));
}

const vec2 globe = ${point(marks.lamp)};
void main() {
  vec3 light = room(uv);
  if (flow > .02) water(light);
  breath(light);
  light = mix(light, vec3(.55, .36, .16) * (byHob + stick.z * .25), splinter());
  light += crown() * 1.5 + struck();

  // What's bright spreads a little in the eye.
  vec2 toLamp = (uv - globe) * vec2(1., 1. / ASPECT), toRing = (uv - burner) * vec2(1., 1. / ASPECT);
  light += lamplight * vec3(1., .60, .27) * (.0022 / (dot(toLamp, toLamp) + .008));
  light += ringlight * vec3(.06, .20, 1.) * (.0006 / (dot(toRing, toRing) + .006));

  light *= exposure;
  vec2 rim = (uv - .5) * vec2(1., .92);
  light *= 1. - .62 * smoothstep(.16, .62, dot(rim, rim) * 1.5);
  float strongest = max(max(light.r, light.g), light.b), kept = 1. - exp(-strongest);
  vec3 own = light * (kept / max(strongest, 1e-5)), each = 1. - exp(-light);
  vec3 seen = mix(own, each, .55);
  seen = mix(seen, vec3(dot(seen, vec3(.3, .5, .2))), .0);
  seen = pow(clamp(seen, 0., 1.), vec3(1. / 2.2));
  seen = mix(seen, seen * seen * (3. - 2. * seen), .22);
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
  canvas.addEventListener('webglcontextrestored', () => { at = prepare(gl, images) })

  let eye // how wide the eye is open, as the log of the exposure
  let last

  /** The frame fills the canvas, and loses its edges when the canvas is another shape. */
  function crop() {
    const shape = canvas.width / canvas.height / (10 / 9)
    const wide = Math.min(1, shape), high = Math.min(1, 1 / shape)
    return [(1 - wide) / 2, (1 - high) / 2, wide, high]
  }

  function draw(state) {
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
    const bright = LIGHTS.reduce((sum, light) => sum + strength[light] * brightness[light], 0)
    const wanted = Math.log(0.52 / Math.pow(bright + 0.0004, 0.74))
    const passed = last === undefined ? Infinity : clamp(now - last, 0, 1)
    last = now
    eye = passed === Infinity ? wanted : wanted + (eye - wanted) * Math.exp(-passed / (wanted > eye ? 1.5 : 0.22))

    const sum = place => [0, 1, 2].map(i => LIGHTS.reduce((total, light) => total + strength[light] * lit[place][light][i], 0))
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
    const match = state.match
    const [x0, y0] = marks.match_from, [x1, y1] = marks.match_to
    gl.uniform4fv(at.stick, match ? [mix(x0, x1, match.at), mix(y0, y1, match.at) - 0.05 * Math.sin(Math.PI * match.at), match.lit * (1 + 0.1 * waver), 1] : [0, 0, 0, 0])
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
  }

  return { draw, places }
}
