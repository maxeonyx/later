// One HTML file with everything inside it: node page/build.js
import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'

process.chdir(new URL('..', import.meta.url).pathname)
const target = 'wasm32-unknown-unknown'
execFileSync('cargo', ['build', '--release', '--lib', '--target', target], { stdio: 'inherit' })

const text = path => readFileSync(path, 'utf8')
const base64 = path => readFileSync(path).toString('base64')
const { names } = await import('./picture.js')

const parts = {
  STYLE: text('page/page.css'),
  SCRIPT: ['interpreter', 'house', 'visit', 'text', 'kitchen/layout', 'picture', 'page'].map(name => text(`page/${name}.js`).replace(/^import .*\n|^export /gm, '')).join('\n'),
  IMAGES: JSON.stringify(Object.fromEntries(names.map(name => [name, `data:image/webp;base64,${base64(`page/kitchen/${name}.webp`)}`]))),
  KITCHEN: text('page/kitchen.later'),
  WASM: base64(`target/${target}/release/later.wasm`),
}
const fill = template => template.replace(/\{\{([A-Z_]+)\}\}/g, (_, name) => fill(parts[name]))
mkdirSync('page/dist', { recursive: true })
writeFileSync('page/dist/index.html', fill(text('page/index.html')))
console.log('page/dist/index.html')
