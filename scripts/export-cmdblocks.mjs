import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const maps = path.join(root, 'public', 'maps')
const meta = JSON.parse(fs.readFileSync(path.join(maps, 'parkour.json'), 'utf8'))
const bin = fs.readFileSync(path.join(maps, 'parkour.bin'))
const [SX, SY, SZ] = meta.size
const [MX, MY, MZ] = meta.min
const data = new Uint16Array(SX * SY * SZ)
let at = 0
for (let i = 0; i < bin.length; i += 6) {
  const n = bin.readUInt32LE(i)
  const id = bin.readUInt16LE(i + 4)
  if (id) data.fill(id, at, at + n)
  at += n
}
const get = (x, y, z) => {
  const ix = x - MX, iy = y - MY, iz = z - MZ
  if (ix < 0 || iy < 0 || iz < 0 || ix >= SX || iy >= SY || iz >= SZ) return 0
  return data[(iy * SZ + iz) * SX + ix]
}
const nameOf = (id) => (meta.palette[id] || 'minecraft:air').replace('minecraft:', '').split('[')[0]
const COMP = /^(redstone_wire|repeater|comparator|redstone_torch|redstone_wall_torch|redstone_block|observer|command_block|chain_command_block|repeating_command_block|target|note_block|redstone_lamp)$/
const TRIG = /(^lever$|_button$|_pressure_plate$|^tripwire_hook$|^daylight_detector$)/
const out = []
for (const b of meta.blockEntities) {
  if (b.id !== 'minecraft:command_block') continue
  const kindName = nameOf(get(b.x, b.y, b.z))
  const seen = new Set()
  const q = [[b.x, b.y, b.z]]
  const triggers = new Map()
  const key = (x, y, z) => x + ',' + y + ',' + z
  seen.add(key(b.x, b.y, b.z))
  while (q.length) {
    const [x, y, z] = q.shift()
    for (let dx = -2; dx <= 2; dx++) for (let dy = -2; dy <= 2; dy++) for (let dz = -2; dz <= 2; dz++) {
      const m = Math.max(Math.abs(dx), Math.abs(dy), Math.abs(dz))
      const nx = x + dx, ny = y + dy, nz = z + dz
      const n = nameOf(get(nx, ny, nz))
      if (m <= 2 && TRIG.test(n)) triggers.set(key(nx, ny, nz), [nx, ny, nz, n])
      if (m <= 1 && COMP.test(n) && !seen.has(key(nx, ny, nz))) {
        seen.add(key(nx, ny, nz))
        q.push([nx, ny, nz])
      }
    }
    if (seen.size > 400) break
  }
  const cmd = String(b.Command || '').trim().replace(/^\//, '')
  out.push({ x: b.x, y: b.y, z: b.z, c: cmd, auto: b.auto ? 1 : 0, kind: kindName, powered: b.powered ? 1 : 0, triggers: [...triggers.values()] })
}
const sp = path.join(maps, 'parkour-state.json')
const state = JSON.parse(fs.readFileSync(sp, 'utf8'))
state.cmdblocks = out
fs.writeFileSync(sp, JSON.stringify(state))
for (const c of out) console.log(c.x, c.y, c.z, c.kind, 'auto' + c.auto, c.c.slice(0, 60), '=>', c.triggers.map((t) => t.join(' ')).join(' | ') || 'NO TRIGGER')
