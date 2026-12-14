import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { ID } from '../src/common/blocks.js'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const SX = 192, SY = 160, SZ = 192, OX = 96, OZ = 96
const data = new Uint8Array(SX * SY * SZ)

const put = (x, y, z, id) => {
  const ix = x + OX, iz = z + OZ
  if (ix < 0 || ix >= SX || iz < 0 || iz >= SZ || y < 0 || y >= SY) return
  data[(y * SZ + iz) * SX + ix] = id
}
const get = (x, y, z) => {
  const ix = x + OX, iz = z + OZ
  if (ix < 0 || ix >= SX || iz < 0 || iz >= SZ || y < 0 || y >= SY) return 0
  return data[(y * SZ + iz) * SX + ix]
}

const B = (n) => {
  if (!ID[n]) throw new Error('unknown block ' + n)
  return ID[n]
}
const SAND = B('sand'), SANDSTONE = B('sandstone'), CUT = B('cut_sandstone'), CHISEL = B('chiseled_sandstone')
const QUARTZ = B('quartz_block'), PILLAR = B('quartz_pillar'), PRISM = B('prismarine'), MOSS = B('green_wool')
const ICE = B('ice'), PLANKS = B('oak_planks'), SHELL = B('dark_oak_planks'), SHELL2 = B('brown_wool')
const TURTLE = B('green_wool'), DARKGREEN = B('green_concrete' in ID ? 'green_concrete' : 'green_wool'), EYE = B('black_wool')
const SCUTE = B('brown_terracotta')

const hash = (x, y, z) => {
  let h = (x * 374761393 + y * 668265263 + z * 2147483647) | 0
  h = (h ^ (h >>> 13)) * 1274126177
  h = h ^ (h >>> 16)
  return (h >>> 0) / 4294967296
}
const smooth = (t) => t * t * (3 - 2 * t)
const noise = (x, z, s) => {
  const x0 = Math.floor(x), z0 = Math.floor(z)
  const fx = smooth(x - x0), fz = smooth(z - z0)
  const a = hash(x0, z0, s), b = hash(x0 + 1, z0, s), c = hash(x0, z0 + 1, s), d = hash(x0 + 1, z0 + 1, s)
  return (a * (1 - fx) + b * fx) * (1 - fz) + (c * (1 - fx) + d * fx) * fz
}

const surface = (x, z, s) => {
  const n = noise(x * 0.22, z * 0.22, s + 7)
  const m = noise(x * 0.3 + 40, z * 0.3 - 11, s + 19)
  if (n > 0.7) return PRISM
  if (n < 0.24) return MOSS
  if (m > 0.66) return SANDSTONE
  if (m < 0.18) return CUT
  return SAND
}

const body = (x, y, top, z, s, k) => {
  const depth = top - y
  if (depth === 0) return surface(x, z, s)
  if (depth <= 2) return noise(x * 0.4, z * 0.4, s + 3) > 0.35 ? SANDSTONE : SAND
  const n = noise(x * 0.35 + y * 0.2, z * 0.35, s + 5)
  if (n > 0.82) return PRISM
  if (n < 0.14) return MOSS
  return k > 0.7 ? SAND : SANDSTONE
}

const island = (cx, top, cz, rx, rz, depth, s) => {
  const R = Math.max(rx, rz) + 3
  for (let x = Math.floor(cx - R); x <= Math.ceil(cx + R); x++) {
    for (let z = Math.floor(cz - R); z <= Math.ceil(cz + R); z++) {
      const dx = (x - cx) / rx, dz = (z - cz) / rz
      const wob = 1 + (noise(x * 0.18, z * 0.18, s) - 0.5) * 0.55
      const d = Math.sqrt(dx * dx + dz * dz) / wob
      if (d > 1) continue
      const h = Math.max(1, Math.round(depth * Math.pow(1 - d * d, 0.8) * (0.8 + noise(x * 0.3, z * 0.3, s + 2) * 0.5)))
      const rise = d < 0.45 && noise(x * 0.25, z * 0.25, s + 9) > 0.62 ? 1 : 0
      for (let y = top - h + 1; y <= top + rise; y++) put(x, y, z, body(x, y, top + rise, z, s, noise(x * 0.5, z * 0.5, s + 1)))
    }
  }
}

const arc = (R, a0, a1, width, top, depth, s) => {
  const steps = Math.ceil(((a1 - a0) * R) / 2)
  for (let i = 0; i <= steps; i++) {
    const a = a0 + ((a1 - a0) * i) / steps
    const edge = Math.min(i, steps - i) / Math.max(1, steps * 0.25)
    const w = width * Math.min(1, 0.45 + edge * 0.55)
    const y = top + Math.round(Math.sin(a * 3 + s) * 1.2)
    island(Math.cos(a) * R, y, Math.sin(a) * R, w, w, depth * Math.min(1, 0.5 + edge * 0.5), s + i)
  }
}

const column = (cx, cz, y0, y1) => {
  for (let y = y0; y <= y1; y++) {
    for (let dx = 0; dx < 2; dx++) for (let dz = 0; dz < 2; dz++) put(cx + dx, y, cz + dz, PILLAR)
  }
  for (let dx = -1; dx <= 2; dx++) for (let dz = -1; dz <= 2; dz++) put(cx + dx, y1 + 1, cz + dz, CUT)
  for (let dx = -2; dx <= 3; dx++) for (let dz = -2; dz <= 3; dz++) {
    const edge = dx === -2 || dx === 3 || dz === -2 || dz === 3
    if (!(edge && (dx === -2 || dx === 3) && (dz === -2 || dz === 3))) put(cx + dx, y1 + 2, cz + dz, edge ? CUT : SANDSTONE)
  }
  for (let dx = -1; dx <= 2; dx++) for (let dz = -1; dz <= 2; dz++) put(cx + dx, y1 + 3, cz + dz, CHISEL)
}

const bar = (x0, z0, x1, z1, y) => {
  const n = Math.max(Math.abs(x1 - x0), Math.abs(z1 - z0))
  for (let i = 0; i <= n; i++) {
    const x = Math.round(x0 + ((x1 - x0) * i) / n), z = Math.round(z0 + ((z1 - z0) * i) / n)
    put(x, y, z, QUARTZ)
    put(x + 1, y, z, QUARTZ)
    put(x, y, z + 1, QUARTZ)
    put(x + 1, y, z + 1, QUARTZ)
    put(x, y + 1, z, QUARTZ)
    put(x + 1, y + 1, z, QUARTZ)
  }
}

const stairs = (x, z, dx, dz, y, n) => {
  for (let i = 0; i < n; i++) {
    for (let w = -1; w <= 1; w++) {
      const px = x + dx * i + (dz ? w : 0), pz = z + dz * i + (dx ? w : 0)
      for (let yy = y - 4; yy <= y + i; yy++) put(px, yy, pz, yy === y + i ? PLANKS : SANDSTONE)
    }
  }
}

const iceBlob = (cx, cy, cz, r, s) => {
  for (let x = -r; x <= r; x++) for (let y = -r; y <= r; y++) for (let z = -r; z <= r; z++) {
    const d = Math.sqrt(x * x + y * y * 1.4 + z * z)
    if (d <= r + 0.3 && hash(cx + x, cy + y + s, cz + z) > 0.18 + d / (r * 3)) put(cx + x, cy + y, cz + z, ICE)
  }
}

island(0, 100, 0, 8.5, 8.5, 7, 1)
for (let x = -6; x <= 6; x++) for (let z = -6; z <= 6; z++) {
  if (Math.abs(x) + Math.abs(z) <= 8) {
    put(x, 100, z, surface(x, z, 1))
    if (!get(x, 99, z)) put(x, 99, z, SANDSTONE)
  }
}

for (let x = -9; x <= 9; x++) for (let z = -9; z <= 9; z++) for (let y = 101; y <= 106; y++) put(x, y, z, 0)

const PR = 17
for (let k = 0; k < 6; k++) {
  const a = (k * Math.PI) / 3
  const px = Math.round(Math.cos(a) * PR), pz = Math.round(Math.sin(a) * PR)
  island(px, 100, pz, 5, 5, 6, 20 + k)
  for (let dx = -1; dx <= 2; dx++) for (let dz = -1; dz <= 2; dz++) put(px + dx, 100, pz + dz, SANDSTONE)
  column(px, pz, 101, 107)
}
for (let k = 0; k < 6; k++) {
  const a0 = (k * Math.PI) / 3, a1 = ((k + 1) * Math.PI) / 3
  const x0 = Math.round(Math.cos(a0) * PR), z0 = Math.round(Math.sin(a0) * PR)
  const x1 = Math.round(Math.cos(a1) * PR), z1 = Math.round(Math.sin(a1) * PR)
  if (k % 2 === 0) bar(x0, z0, x1, z1, 102)
  const am = a0 + Math.PI / 6
  island(Math.cos(am) * 11.5, 99 + (k % 2), Math.sin(am) * 11.5, 3, 3, 3, 40 + k)
  island(Math.cos(am) * 25, 99 - (k % 3), Math.sin(am) * 25, 4.5, 4.5, 5, 60 + k)
}

arc(33, 0.15, 1.35, 6, 98, 9, 100)
arc(33, 1.75, 2.95, 6, 99, 9, 120)
arc(33, 3.35, 4.55, 6, 97, 9, 140)
arc(33, 4.95, 6.1, 6, 98, 9, 160)
stairs(-27, 7, 1, 0, 98, 5)
stairs(24, -18, -1, 0, 98, 5)
stairs(8, 26, 0, -1, 97, 5)

island(0, 96, -46, 15, 13, 18, 200)
island(-44, 94, -14, 10, 11, 15, 210)
island(46, 98, -10, 9, 10, 14, 220)
island(38, 95, 40, 10, 9, 14, 230)
island(-34, 96, 38, 9, 9, 13, 240)
island(2, 97, 56, 8, 8, 11, 250)
island(-62, 100, 12, 5, 5, 7, 260)
island(66, 102, 22, 5, 5, 7, 270)
island(-14, 103, -72, 5, 5, 6, 280)
island(22, 101, -66, 4, 4, 6, 290)
island(70, 99, -36, 4, 4, 5, 300)
island(-56, 98, -44, 5, 5, 6, 310)
island(-22, 104, 70, 4, 4, 5, 320)
island(60, 104, 56, 4, 4, 5, 330)

const standAt = (x, y, z) => get(x, y - 1, z) && !get(x, y, z) && !get(x, y + 1, z)
const reach = () => {
  const cols = new Map()
  const all = []
  for (let x = -92; x <= 92; x++) for (let z = -92; z <= 92; z++) for (let y = 70; y <= 108; y++) {
    if (standAt(x, y, z)) {
      const k = x + ',' + z
      if (!cols.has(k)) cols.set(k, [])
      cols.get(k).push(y)
      all.push([x, y, z])
    }
  }
  const seen = new Set(['0,101,0'])
  const q = [[0, 101, 0]]
  while (q.length) {
    const [x, y, z] = q.pop()
    for (let dx = -3; dx <= 3; dx++) for (let dz = -3; dz <= 3; dz++) {
      if (!dx && !dz) continue
      const dist = Math.hypot(dx, dz)
      if (dist > 3.2) continue
      for (const ny of cols.get(x + dx + ',' + (z + dz)) || []) {
        const dy = ny - y
        if ((dist <= 1.5 ? dy <= 1 : dy <= 0 && dy >= -10) && !seen.has(`${x + dx},${ny},${z + dz}`)) {
          seen.add(`${x + dx},${ny},${z + dz}`)
          q.push([x + dx, ny, z + dz])
        }
      }
    }
  }
  return { all, seen }
}

for (let iter = 0; iter < 120; iter++) {
  const { all, seen } = reach()
  const good = all.filter(([x, y, z]) => seen.has(`${x},${y},${z}`))
  const bad = all.filter(([x, y, z]) => !seen.has(`${x},${y},${z}`))
  if (!bad.length) break
  let best = null
  for (const b of bad) {
    for (const a of good) {
      const h = Math.hypot(a[0] - b[0], a[2] - b[2])
      const dy = Math.abs(a[1] - b[1])
      if (dy > h) continue
      const c = h + dy * 0.3
      if (!best || c < best.c) best = { c, a, b, h }
    }
  }
  if (!best) break
  const { a, b, h } = best
  const n = Math.max(1, Math.ceil(h))
  const px = (b[2] - a[2]) / h, pz = -(b[0] - a[0]) / h
  for (let i = 1; i < n; i++) {
    const t = i / n
    const x = a[0] + (b[0] - a[0]) * t, z = a[2] + (b[2] - a[2]) * t
    const y = Math.round(a[1] + (b[1] - a[1]) * t)
    for (let w = -1; w <= 1; w++) {
      const X = Math.round(x + px * w), Z = Math.round(z + pz * w)
      put(X, y, Z, 0)
      put(X, y + 1, Z, 0)
      put(X, y - 1, Z, w === 0 ? CUT : SAND)
      put(X, y - 2, Z, SANDSTONE)
    }
  }
}

const blobs = 
[[-50, 112, -50], [-26, 116, -60], [30, 118, -52], [56, 110, -24], [62, 114, 36], [20, 112, 66], [-40, 112, 54], [-68, 108, 26], [-10, 120, 10], [14, 124, -18], [-72, 106, -22], [74, 110, 6], [-30, 108, -30], [40, 104, 20]]
blobs.forEach(([x, y, z], i) => iceBlob(x, y, z, 3 + (i % 3), i))

const TY = 132
const ball = (cx, cy, cz, rx, ry, rz, fn) => {
  for (let x = -rx; x <= rx; x++) for (let y = -ry; y <= ry; y++) for (let z = -rz; z <= rz; z++) {
    if ((x * x) / (rx * rx) + (y * y) / (ry * ry) + (z * z) / (rz * rz) <= 1.02) put(cx + x, cy + y, cz + z, fn(x, y, z))
  }
}
ball(0, TY, 0, 9, 4, 11, (x, y, z) => (y >= 2 ? ((Math.abs(x) + Math.abs(z)) % 5 === 0 ? SCUTE : SHELL) : y >= 0 ? SHELL2 : TURTLE))
ball(0, TY - 1, -14, 3, 2, 4, () => TURTLE)
put(-2, TY, -18, EYE)
put(2, TY, -18, EYE)
ball(-9, TY - 2, -8, 3, 1, 2, () => TURTLE)
ball(9, TY - 2, -8, 3, 1, 2, () => TURTLE)
ball(-8, TY - 2, 10, 2, 1, 3, () => TURTLE)
ball(8, TY - 2, 10, 2, 1, 3, () => TURTLE)
ball(0, TY - 1, 13, 1, 1, 2, () => TURTLE)
for (let x = -6; x <= 6; x++) for (let z = -6; z <= 6; z++) {
  if (Math.max(Math.abs(x), Math.abs(z)) <= 5 && Math.abs(x) + Math.abs(z) <= 8) {
    for (let y = TY + 2; y <= TY + 4; y++) put(x, y, z, SANDSTONE)
    put(x, TY + 5, z, (x + z) % 2 === 0 ? CUT : QUARTZ)
  }
}
const SPAWN_Y = TY + 6

const runs = []
let prev = data[0], n = 1
for (let i = 1; i < data.length; i++) {
  if (data[i] === prev) n++
  else {
    runs.push([n, prev])
    prev = data[i]
    n = 1
  }
}
runs.push([n, prev])
const buf = Buffer.alloc(runs.length * 5)
runs.forEach(([c, id], i) => {
  buf.writeUInt32LE(c, i * 5)
  buf[i * 5 + 4] = id
})
fs.writeFileSync(path.join(root, 'public', 'maps', 'turtle-isles.bin'), buf)
console.log(`turtle-isles.bin ${buf.length} bytes, spawn y ${SPAWN_Y} floor ${get(0, SPAWN_Y - 1, 0)} air ${get(0, SPAWN_Y, 0)} ${get(0, SPAWN_Y + 1, 0)}`)
