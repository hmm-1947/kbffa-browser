import fs from 'fs'
import path from 'path'
import { fileURLToPath } from 'url'

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), '..')
const maps = path.join(root, 'public', 'maps')
const meta = JSON.parse(fs.readFileSync(path.join(maps, 'parkour.json'), 'utf8'))
const blocks = JSON.parse(fs.readFileSync(path.join(maps, 'parkour-blocks.json'), 'utf8'))
const [sx, sy, sz] = meta.size
const barrier = blocks.states.findIndex(s => s && s.name === 'barrier')
const WALL_BASE = 75
const CEILING = 160

const bin = fs.readFileSync(path.join(maps, 'parkour.bin'))
const data = new Uint16Array(sx * sy * sz)
let at = 0
for (let i = 0; i < bin.length; i += 6) {
  const n = bin.readUInt32LE(i)
  const id = bin.readUInt16LE(i + 4)
  if (id) data.fill(id, at, at + n)
  at += n
}

const layer = sx * sz
const solid = id => id !== 0 && blocks.states[id]?.solid
let columns = 0
let added = 0
for (let z = 0; z < sz; z++) {
  for (let x = 0; x < sx; x++) {
    const col = z * sx + x
    let top = -1
    for (let y = sy - 1; y >= 0; y--) if (solid(data[y * layer + col])) { top = y; break }
    if (top < WALL_BASE || data[top * layer + col] !== barrier) continue
    let wall = true
    for (let y = WALL_BASE; y <= top; y++) if (data[y * layer + col] !== barrier) { wall = false; break }
    if (!wall || top === CEILING) continue
    columns++
    for (let y = top + 1; y <= CEILING; y++) {
      if (data[y * layer + col] !== 0) continue
      data[y * layer + col] = barrier
      added++
    }
  }
}

const runs = []
let prev = data[0]
let n = 1
for (let i = 1; i < data.length; i++) {
  if (data[i] === prev) n++
  else {
    runs.push([n, prev])
    prev = data[i]
    n = 1
  }
}
runs.push([n, prev])
const out = Buffer.alloc(runs.length * 6)
runs.forEach(([count, id], i) => {
  out.writeUInt32LE(count, i * 6)
  out.writeUInt16LE(id, i * 6 + 4)
})
fs.writeFileSync(path.join(maps, 'parkour.bin'), out)
console.log(`walls extended: ${columns} columns, ${added} barrier blocks, parkour.bin ${bin.length} -> ${out.length} bytes`)
