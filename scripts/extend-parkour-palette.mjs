import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const maps = path.join(root, 'public', 'maps')
const metaPath = path.join(maps, 'parkour.json')
const meta = JSON.parse(fs.readFileSync(metaPath, 'utf8'))
const packs = JSON.parse(fs.readFileSync(path.join(maps, 'parkour-datapacks.json'), 'utf8'))
const cmds = JSON.parse(fs.readFileSync(path.join(root, '.pkimport', 'cmds.json'), 'utf8'))

const lines = []
for (const [k, v] of Object.entries(packs)) {
  if (!k.endsWith('.mcfunction')) continue
  for (const l of v.split(/\r?\n/)) {
    const t = l.trim()
    if (t && t[0] !== '#') lines.push(t)
  }
}
for (const c of cmds) lines.push(c.c.replace(/^\//, ''))

const norm = (spec) => {
  const m = spec.match(/^(?:minecraft:)?([a-z0-9_]+)(?:\[(.*?)\])?(?:\{.*)?$/)
  if (!m) return null
  const props = m[2] ? m[2].split(',').map((x) => x.trim()).filter(Boolean).sort() : []
  return 'minecraft:' + m[1] + (props.length ? '[' + props.join(',') + ']' : '')
}

const specs = new Set()
for (const l of lines) {
  const t = l.replace(/\{[^}]*\}/g, '').split(/\s+/)
  let i = t.indexOf('setblock')
  if (i >= 0 && t[i + 4]) specs.add(t[i + 4])
  i = t.indexOf('fill')
  if (i >= 0 && t[i + 7]) specs.add(t[i + 7])
}

const have = new Set(meta.palette)
let added = 0
for (const s of specs) {
  if (s[0] === '#') continue
  const n = norm(s)
  if (!n || have.has(n)) continue
  have.add(n)
  meta.palette.push(n)
  added++
}
fs.writeFileSync(metaPath, JSON.stringify(meta))
console.log('specs', specs.size, 'added', added, 'palette', meta.palette.length)
