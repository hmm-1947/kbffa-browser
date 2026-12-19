import fs from 'node:fs'
import path from 'node:path'
import { gunzipSync } from 'node:zlib'
import { fileURLToPath } from 'node:url'
import { parseNbt, readRegion, chunkSections } from './anvil.mjs'

const here = path.dirname(fileURLToPath(import.meta.url))
const bundledWorld = path.resolve(here, '..', '.pkimport', 'Parkour Paradise 3')
const src = path.resolve(process.argv[2] || bundledWorld)
const bundled = src === bundledWorld
const outDir = path.resolve(here, '..', 'public', 'maps')
const MIN = [-320, 0, 752]
const MAX = [159, 207, 1183]
const SX = MAX[0] - MIN[0] + 1, SY = MAX[1] - MIN[1] + 1, SZ = MAX[2] - MIN[2] + 1
const data = new Uint16Array(SX * SY * SZ)
const palette = ['minecraft:air']
const pIndex = new Map([['minecraft:air', 0]])
const AIR = new Set(['minecraft:air', 'minecraft:cave_air', 'minecraft:void_air'])
const stateKey = (name, props) => {
  const ks = Object.keys(props).sort()
  return ks.length ? `${name}[${ks.map((k) => `${k}=${props[k]}`).join(',')}]` : name
}
const idOf = (key) => {
  let i = pIndex.get(key)
  if (i === undefined) { i = palette.length; palette.push(key); pIndex.set(key, i) }
  return i
}
const plain = (v) => {
  if (v && typeof v === 'object' && 'hi' in v && 'lo' in v) return Number((BigInt.asIntN(64, (BigInt(v.hi) << 32n) | BigInt(v.lo))))
  if (Buffer.isBuffer(v)) return [...v]
  if (Array.isArray(v)) return v.map(plain)
  if (v && typeof v === 'object') { const o = {}; for (const k in v) o[k] = plain(v[k]); return o }
  return v
}
const inside = (x, y, z) => x >= MIN[0] && x <= MAX[0] && y >= MIN[1] && y <= MAX[1] && z >= MIN[2] && z <= MAX[2]
const blockEntities = []
const entities = []
const scan = (dir, fn) => {
  if (!fs.existsSync(dir)) return
  for (const f of fs.readdirSync(dir).filter((f) => f.endsWith('.mca'))) {
    if (!fs.statSync(path.join(dir, f)).size) continue
    const [, rx, rz] = f.replace('.mca', '').split('.').map(Number)
    for (const c of readRegion(path.join(dir, f))) fn(rx, rz, c)
  }
}
const dim = path.join(src, 'dimensions', 'minecraft', 'overworld')
scan(path.join(dim, 'region'), (rx, rz, { cx, cz, nbt }) => {
  const r = nbt.Level || nbt
  if (r.Status && !/full/.test(r.Status)) return
  const bx = (rx * 32 + cx) * 16, bz = (rz * 32 + cz) * 16
  if (bx + 15 < MIN[0] || bx > MAX[0] || bz + 15 < MIN[2] || bz > MAX[2]) return
  for (const b of r.block_entities || []) if (inside(b.x, b.y, b.z)) blockEntities.push(plain(b))
  for (const s of chunkSections(r)) {
    const ids = s.palette.map((n, i) => (AIR.has(n) ? 0 : idOf(stateKey(n, s.props[i] || {}))))
    for (let i = 0; i < 4096; i++) {
      const id = ids[s.idx ? s.idx[i] : 0]
      if (!id) continue
      const x = bx + (i & 15), z = bz + ((i >> 4) & 15), y = s.y * 16 + (i >> 8)
      if (!inside(x, y, z)) continue
      data[((y - MIN[1]) * SZ + (z - MIN[2])) * SX + (x - MIN[0])] = id
    }
  }
})
scan(path.join(dim, 'entities'), (rx, rz, { nbt }) => {
  for (const e of nbt.Entities || []) {
    const p = plain(e)
    if (p.Pos && inside(Math.floor(p.Pos[0]), Math.floor(p.Pos[1]), Math.floor(p.Pos[2]))) entities.push(p)
  }
})
const runs = []
let prev = data[0], run = 0
for (let i = 0; i < data.length; i++) {
  if (data[i] === prev) run++
  else { runs.push(run, prev); prev = data[i]; run = 1 }
}
runs.push(run, prev)
const bin = Buffer.alloc((runs.length / 2) * 6)
for (let i = 0, o = 0; i < runs.length; i += 2, o += 6) { bin.writeUInt32LE(runs[i], o); bin.writeUInt16LE(runs[i + 1], o + 4) }
fs.mkdirSync(outDir, { recursive: true })
fs.writeFileSync(path.join(outDir, 'parkour.bin'), bin)
const level = parseNbt(gunzipSync(fs.readFileSync(path.join(src, 'level.dat')))).Data
const enabledDatapacks = bundled ? ['main', 'menu', 'random', 'time']
  : level?.DataPacks?.Enabled?.filter(name => name.startsWith('file/')).map(name => name.slice(5))
const latchedPlateDoors = bundled ? [{ plate: [4, 38, 897], door: [-3, 41, 907] }] : undefined
fs.writeFileSync(path.join(outDir, 'parkour.json'), JSON.stringify({ name: path.basename(src), min: MIN, size: [SX, SY, SZ], spawn: { x: -33.5, y: 131, z: 766.5 }, palette, blockEntities, entities, enabledDatapacks, latchedPlateDoors }))
const dp = path.join(src, 'datapacks')
const fns = {}
const walk = (d) => {
  for (const e of fs.readdirSync(d, { withFileTypes: true })) {
    const p = path.join(d, e.name)
    if (e.isDirectory()) walk(p)
    else if (/\.(mcfunction|json)$/.test(e.name)) fns[path.relative(dp, p).replace(/\\/g, '/')] = fs.readFileSync(p, 'utf8')
  }
}
if (fs.existsSync(dp)) walk(dp)
const timerFunctions = 'time/data/time/function/'
const timerLoad = 'time/data/minecraft/tags/function/load.json'
if (bundled) {
  if (fns[timerLoad]) fns[timerLoad] = fns[timerLoad].replace(/,\s*"time:tick_5"/, '')
  for (const key of Object.keys(fns)) {
    if (key.startsWith(timerFunctions + 'afk/') || key === timerFunctions + 'tick_5.mcfunction') {
      delete fns[key]
    } else if (key.startsWith(timerFunctions)) {
      fns[key] = fns[key].replaceAll(',tag=!afk', '')
    }
  }
}
fs.writeFileSync(path.join(outDir, 'parkour-datapacks.json'), JSON.stringify(fns))
console.log('palette', palette.length, 'runs', runs.length / 2, 'bin', bin.length, 'be', blockEntities.length, 'entities', entities.length, 'files', Object.keys(fns).length)
