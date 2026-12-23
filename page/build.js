// One HTML file with everything inside it: node page/build.js
import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'

process.chdir(new URL('..', import.meta.url).pathname)
const target = 'wasm32-unknown-unknown'
execFileSync('cargo', ['build', '--release', '--lib', '--target', target], { stdio: 'inherit' })

const text = path => readFileSync(path, 'utf8')
const base64 = path => readFileSync(path).toString('base64')
const { names } = await import('./picture.js')

/** A module as one statement. Only what it exports gets out, so two can use the same name inside. */
function closed(name) {
  const source = text(`page/${name}.js`)
  const given = [...source.matchAll(/^export (?:async )?(?:const|function|class) (\w+)/gm)].map(([, name]) => name).join(', ')
  return `const { ${given} } = (() => {\n${opened(source)}\nreturn { ${given} }\n})()`
}
const opened = source => source.replace(/^import .*\n|^export /gm, '')

const parts = {
  STYLE: text('page/page.css'),
  FONT: `data:font/woff2;base64,${base64('page/type/fantasque.woff2')}`,
  SCRIPT: [...['interpreter', 'house', 'visit', 'moments', 'text', 'strike', 'pencil', 'kitchen/layout', 'picture', 'hill', 'sound'].map(closed), `{\n${opened(text('page/page.js'))}}`].join('\n'),
  IMAGES: JSON.stringify(Object.fromEntries(names.map(name => [name, `data:image/webp;base64,${base64(`page/kitchen/${name}.webp`)}`]))),
  KITCHEN: text('page/kitchen.later'),
  WASM: base64(`target/${target}/release/later.wasm`),
}
const fill = template => template.replace(/\{\{([A-Z_]+)\}\}/g, (_, name) => fill(parts[name]))
mkdirSync('page/dist', { recursive: true })
writeFileSync('page/dist/index.html', fill(text('page/index.html')))
console.log('page/dist/index.html')
