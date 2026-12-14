import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { ID } from '../src/common/blocks.js'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const SX = 192, SY = 160, SZ = 192, OX = 96, OZ = 96
const data = new Uint8Array(SX * SY * SZ)

const put = (x, y, z, id) => {
  x = Math.round(x)
  y = Math.round(y)
  z = Math.round(z)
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

const ORANGE = B('orange_terracotta'), BROWN = B('brown_terracotta'), CREAM = B('sandstone'), CUT = B('cut_sandstone')
const WHITE = B('white_terracotta'), RED = B('red_terracotta'), DIRT = B('coarse_dirt'), GRASS = B('grass')
const ANDESITE = B('andesite'), GRAYT = B('light_gray_terracotta'), PURP = B('purpur_block'), PURPP = B('purpur_pillar')
const LOG = B('dark_oak_log'), DLEAF = B('dark_oak_leaves'), OLEAF = B('oak_leaves')
const MOSSB = B('mossy_stone_bricks'), MOSSC = B('mossy_cobblestone'), SB = B('stone_bricks')
const LAPIS = B('lapis_block'), OBS = B('obsidian'), CRS = B('cut_red_sandstone'), PODZOL = B('podzol')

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

const SEQ_MAIN = [ORANGE, ORANGE, CREAM, CREAM, BROWN, BROWN, ORANGE, ORANGE, CREAM, BROWN]
const SEQ_DIRT = [ORANGE, ORANGE, BROWN, CREAM, BROWN, ORANGE, ORANGE, BROWN]
const strata = (topFn, seq) => (k, x, z) => (k === 0 ? topFn(x, z) : seq[(k - 1) % seq.length])

const topCream = (x, z) => {
  if (noise(x * 0.22 + 5, z * 0.22, 31) > 0.7) return GRASS
  if (noise(x * 0.3 - 8, z * 0.3 + 2, 47) > 0.76) return ANDESITE
  return noise(x * 0.5, z * 0.5, 3) > 0.7 ? CUT : CREAM
}
const topDirt = (x, z) => (noise(x * 0.13 + 3, z * 0.13 - 7, 59) > 0.62 ? GRASS : noise(x * 0.4, z * 0.4, 61) > 0.85 ? PODZOL : DIRT)
const topOrange = () => ORANGE
const topGrass = () => GRASS

const blob = (shapes, top, thick, s, layer, pw = 0.4, wobAmt = 0.3) => {
  let x0 = 1e9, x1 = -1e9, z0 = 1e9, z1 = -1e9
  for (const [cx, cz, rx, rz] of shapes) {
    x0 = Math.min(x0, cx - rx * 1.5 - 2)
    x1 = Math.max(x1, cx + rx * 1.5 + 2)
    z0 = Math.min(z0, cz - rz * 1.5 - 2)
    z1 = Math.max(z1, cz + rz * 1.5 + 2)
  }
  for (let x = Math.floor(x0); x <= Math.ceil(x1); x++) {
    for (let z = Math.floor(z0); z <= Math.ceil(z1); z++) {
      let d = 1e9
      for (const [cx, cz, rx, rz] of shapes) {
        const dx = (x - cx) / rx, dz = (z - cz) / rz
        d = Math.min(d, Math.sqrt(dx * dx + dz * dz))
      }
      d /= 1 + (noise(x * 0.2, z * 0.2, s) - 0.5) * wobAmt
      if (d > 1) continue
      const h = Math.max(1, Math.round(thick * Math.pow(1 - d, pw)))
      for (let k = 0; k < h; k++) put(x, top - k, z, layer(k, x, z))
    }
  }
}

const spline = (ctrl) => {
  const out = []
  const P = (i) => ctrl[Math.max(0, Math.min(ctrl.length - 1, i))]
  for (let i = 0; i < ctrl.length - 1; i++) {
    const p0 = P(i - 1), p1 = P(i), p2 = P(i + 1), p3 = P(i + 2)
    const n = Math.max(2, Math.ceil(Math.hypot(p2[0] - p1[0], p2[1] - p1[1])))
    for (let s = 0; s < n; s++) {
      const t = s / n, t2 = t * t, t3 = t2 * t
      const f = (a, b, c, d) => 0.5 * (2 * b + (-a + c) * t + (2 * a - 5 * b + 4 * c - d) * t2 + (-a + 3 * b - 3 * c + d) * t3)
      out.push([f(p0[0], p1[0], p2[0], p3[0]), f(p0[1], p1[1], p2[1], p3[1])])
    }
  }
  out.push(ctrl[ctrl.length - 1])
  return out
}

const arcPts = (cx, cz, R, a0, a1) => {
  const n = Math.max(2, Math.ceil(R * Math.abs(a1 - a0)))
  const out = []
  for (let i = 0; i <= n; i++) {
    const a = a0 + ((a1 - a0) * i) / n
    out.push([cx + Math.cos(a) * R, cz + Math.sin(a) * R])
  }
  return out
}

const sweep = (pts, w, y0, y1, thick, layer) => {
  const n = pts.length
  pts.forEach(([px, pz], i) => {
    const edge = Math.min(i, n - 1 - i) / Math.max(1, n * 0.15)
    const ww = w * Math.min(1, 0.55 + edge * 0.45)
    const t = Math.max(2, Math.round(thick * Math.min(1, 0.6 + edge * 0.4)))
    const y = Math.round(y0 + ((y1 - y0) * i) / Math.max(1, n - 1))
    for (let x = Math.floor(px - ww); x <= Math.ceil(px + ww); x++) {
      for (let z = Math.floor(pz - ww); z <= Math.ceil(pz + ww); z++) {
        if (Math.hypot(x - px, z - pz) > ww) continue
        for (let k = 0; k < t; k++) put(x, y - k, z, layer(k))
      }
    }
  })
}

const RIB = (k) => (k < 2 ? ORANGE : k === 2 ? CREAM : BROWN)
const ribbon = (ctrl, y0, y1) => sweep(spline(ctrl), 2.3, y0, y1, 3, RIB)

const pad = (cx, cz, top, r, core) => {
  for (let x = Math.floor(cx - r); x <= Math.ceil(cx + r); x++) {
    for (let z = Math.floor(cz - r); z <= Math.ceil(cz + r); z++) {
      const d = Math.hypot(x - cx, z - cz)
      if (d <= r) put(x, top, z, core && d <= 1.6 ? RED : ORANGE)
    }
  }
}

const found = (x0, z0, w, y) => {
  for (let x = x0; x < x0 + w; x++) for (let z = z0; z < z0 + w; z++) for (let k = 0; k < 4; k++) if (!get(x, y - k, z)) put(x, y - k, z, k < 2 ? ORANGE : BROWN)
}

const thinTree = (x, y, z, h) => {
  for (let i = 0; i < h; i++) put(x, y + i, z, LOG)
  for (let dx = -4; dx <= 4; dx++) {
    for (let dz = -4; dz <= 4; dz++) {
      for (let dy = 0; dy <= 1; dy++) {
        const r2 = dx * dx + dz * dz
        if (r2 <= (dy === 0 ? 16 : 7) && hash(x + dx, y + dy, z + dz) > 0.22) put(x + dx, y + h - 1 + dy, z + dz, DLEAF)
      }
    }
  }
  put(x, y + h, z, DLEAF)
}

const bigTree = (x, y, z, h, r, leaf) => {
  for (let i = 0; i < h; i++) for (let dx = 0; dx < 2; dx++) for (let dz = 0; dz < 2; dz++) put(x + dx, y + i, z + dz, LOG)
  const cy = y + h + 1
  const ry = Math.max(3, Math.round(r * 0.75))
  for (let dx = -r; dx <= r; dx++) {
    for (let dy = -ry; dy <= ry; dy++) {
      for (let dz = -r; dz <= r; dz++) {
        const q = (dx * dx) / (r * r) + (dy * dy) / (ry * ry) + (dz * dz) / (r * r)
        if (q <= 1 && hash(x + dx, cy + dy, z + dz) > 0.12 && !(dx >= 0 && dx < 2 && dz >= 0 && dz < 2 && dy < -1)) put(x + dx, cy + dy, z + dz, leaf)
      }
    }
  }
}

const ruin = (x0, z0, y) => {
  const pil = (x, z, h) => {
    for (let yy = 0; yy < h; yy++) for (let dx = 0; dx < 2; dx++) for (let dz = 0; dz < 2; dz++) put(x + dx, y + yy, z + dz, yy === 0 || yy === h - 1 ? PURP : PURPP)
  }
  pil(x0, z0, 12)
  pil(x0 + 6, z0, 8)
  pil(x0 + 12, z0, 11)
  for (let x = x0; x <= x0 + 7; x++) for (let dz = 0; dz < 2; dz++) for (let dy = 8; dy < 10; dy++) put(x, y + dy, z0 + dz, PURP)
  for (let x = x0 + 6; x <= x0 + 13; x++) for (let dz = 0; dz < 2; dz++) for (let dy = 10; dy < 12; dy++) put(x, y + dy, z0 + dz, PURP)
  for (let dz = 0; dz < 2; dz++) {
    put(x0 + 2, y + 7, z0 + dz, PURP)
    put(x0 + 3, y + 7, z0 + dz, PURP)
    put(x0 + 4, y + 7, z0 + dz, PURP)
    put(x0 + 9, y + 9, z0 + dz, PURP)
    put(x0 + 10, y + 9, z0 + dz, PURP)
  }
  pil(x0 + 3, z0 + 5, 3)
  pil(x0 + 9, z0 + 5, 5)
}

const totem = (x0, z0, y, h) => {
  found(x0 - 1, z0 - 1, 6, y)
  for (let yy = 1; yy <= h; yy++) {
    for (let dx = 0; dx < 4; dx++) for (let dz = 0; dz < 4; dz++) put(x0 + dx, y + yy, z0 + dz, yy % 4 === 0 ? CRS : ORANGE)
  }
  for (let dx = -1; dx <= 4; dx++) for (let dz = -1; dz <= 4; dz++) put(x0 + dx, y + h + 1, z0 + dz, CRS)
  for (let dx = 0; dx < 4; dx++) for (let dz = 0; dz < 4; dz++) put(x0 + dx, y + h + 2, z0 + dz, ORANGE)
  put(x0, y + h - 2, z0 + 3, BROWN)
  put(x0 + 3, y + h - 2, z0 + 3, BROWN)
  put(x0 + 1, y + h - 4, z0 + 3, 0)
  put(x0 + 2, y + h - 4, z0 + 3, 0)
}

const frame = (x0, z0, y) => {
  found(x0 - 1, z0 - 1, 5, y)
  found(x0 + 9, z0 - 1, 5, y)
  for (let yy = 1; yy <= 9; yy++) {
    for (let dx = 0; dx < 3; dx++) for (let dz = 0; dz < 3; dz++) {
      put(x0 + dx, y + yy, z0 + dz, ORANGE)
      put(x0 + 10 + dx, y + yy, z0 + dz, ORANGE)
    }
  }
  for (let x = x0 - 1; x <= x0 + 13; x++) for (let dz = 0; dz < 3; dz++) for (let dy = 10; dy <= 11; dy++) put(x, y + dy, z0 + dz, dy === 11 ? CRS : ORANGE)
  for (let x = x0 + 4; x <= x0 + 8; x++) for (let dz = 0; dz < 3; dz++) put(x, y + 12, z0 + dz, ORANGE)
}

const rTower = (x0, z0, y, h) => {
  found(x0 - 1, z0 - 1, 6, y)
  for (let yy = 1; yy <= h; yy++) {
    const w = yy <= h - 5 ? 4 : 3
    for (let dx = 0; dx < w; dx++) for (let dz = 0; dz < w; dz++) put(x0 + dx, y + yy, z0 + dz, yy % 5 === 0 ? CRS : ORANGE)
  }
  for (let dx = -1; dx <= 4; dx++) for (let dz = -1; dz <= 4; dz++) put(x0 + dx, y + h + 1, z0 + dz, CRS)
  put(x0 + 1, y + h - 2, z0 + 3, 0)
  put(x0 + 2, y + h - 2, z0 + 3, 0)
}

blob([[0, 0, 11, 10], [-12, 2, 5, 6], [12, -2, 5, 6], [1, 12, 6, 5], [-2, -12, 6, 5]], 100, 9, 1, strata(topCream, SEQ_MAIN), 0.45, 0.25)
for (const [px, pz] of [[-11, 3], [10, -4], [-3, -12]]) {
  pad(px, pz, 100, 4, false)
  thinTree(px, 101, pz, 10)
}

blob([[-27, -14, 10, 7]], 99, 5, 5, strata(topOrange, SEQ_MAIN))
blob([[29, -16, 10, 7]], 99, 5, 6, strata(topOrange, SEQ_MAIN))
ruin(-32, -15, 100)
ruin(24, -17, 100)

blob([[-46, -6, 5.5, 5.5]], 98, 4, 9, strata(topGrass, SEQ_DIRT))
bigTree(-47, 99, -7, 5, 4, OLEAF)
blob([[46, -2, 6, 6]], 98, 4, 10, strata(topGrass, SEQ_DIRT))
bigTree(45, 99, -3, 5, 4, OLEAF)

blob([[-34, 30, 16, 14], [-26, 22, 8, 7], [-44, 36, 7, 8]], 97, 7, 11, strata(topDirt, SEQ_DIRT))
blob([[38, 38, 16, 14], [48, 28, 7, 7], [40, 50, 7, 6]], 96, 7, 12, strata(topDirt, SEQ_DIRT))

blob([[12, 54, 8, 8]], 96, 5, 13, strata(topGrass, SEQ_DIRT), 0.4, 0.2)
bigTree(11, 97, 53, 7, 5, DLEAF)

frame(-47, 22, 97)
totem(-44, 32, 97, 11)
totem(-39, 30, 97, 8)
rTower(51, 22, 96, 14)
rTower(46, 19, 96, 8)

ribbon([[-40, 22], [-38, 10], [-28, 3], [-18, 2], [-12, 2]], 97, 100)
ribbon([[46, 24], [42, 12], [32, 5], [20, 1], [14, 0]], 96, 100)
ribbon([[-30, 36], [-20, 38], [-10, 32], [-4, 26], [-1, 18]], 97, 100)
ribbon([[34, 44], [24, 46], [14, 40], [8, 30], [5, 18]], 96, 100)

blob([[-20, 20, 4.5, 4.5]], 99, 4, 21, strata(topOrange, SEQ_MAIN), 0.5, 0.15)
pad(-20, 20, 99, 3.5, true)
sweep(arcPts(-20, 20, 8, 3.5, 5.8), 2.6, 99, 99, 4, (k) => [ANDESITE, ANDESITE, GRAYT, BROWN][k])

blob([[22, 22, 4.5, 4.5]], 99, 4, 22, strata(topOrange, SEQ_MAIN), 0.5, 0.15)
pad(22, 22, 99, 3.5, true)
sweep(arcPts(22, 22, 8, 2.6, 4.9), 2.6, 99, 99, 4, (k) => [CREAM, CREAM, WHITE, BROWN][k])

const blobs = [[-4, 42, 3.5], [-26, 12, 3.5], [0, -24, 4], [-14, -22, 3.5], [16, -22, 3.5], [-52, 20, 3], [56, 46, 3.5], [-6, 66, 4], [26, 66, 3], [-52, 52, 4], [32, 12, 3], [-40, 56, 3]]
blobs.forEach(([x, z, r], i) => blob([[x, z, r, r]], 98 + ((i % 3) - 1), 4, 40 + i, strata(topOrange, SEQ_MAIN), 0.5, 0.2))

const TX = 2, TZ = -8, T0 = 114, TH = 36
for (let y = 0; y < TH; y++) {
  const t = y / (TH - 1)
  const r = 2.6 + 3.6 * Math.sin(Math.PI * Math.min(1, t * 1.12 + 0.06))
  for (let dx = -9; dx <= 9; dx++) {
    for (let dz = -9; dz <= 9; dz++) {
      const nz = 1 + (noise((TX + dx) * 0.5 + y * 0.3, (TZ + dz) * 0.5, 83) - 0.5) * 0.5
      if (Math.hypot(dx / (r * 1.05), dz / (r * 0.9)) <= nz) {
        const h = hash(TX + dx, T0 + y, TZ + dz)
        put(TX + dx, T0 + y, TZ + dz, h < 0.55 ? MOSSB : h < 0.8 ? MOSSC : SB)
      }
    }
  }
}
for (let y = 4; y < TH - 4; y++) {
  for (let dx = -1; dx <= 0; dx++) {
    for (let dz = 9; dz >= -9; dz--) {
      if (get(TX + dx, T0 + y, TZ + dz)) {
        put(TX + dx, T0 + y, TZ + dz, LAPIS)
        put(TX + dx, T0 + y, TZ + dz - 1, LAPIS)
        break
      }
    }
  }
}
for (let y = TH - 1; y <= TH; y++) {
  for (let dx = -3; dx <= 3; dx++) for (let dz = -3; dz <= 3; dz++) if (Math.hypot(dx, dz) <= 2.4) put(TX + dx, T0 + y, TZ + dz, y === TH ? LAPIS : OBS)
}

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
fs.writeFileSync(path.join(root, 'public', 'maps', 'terracotta-isles.bin'), buf)
console.log(`terracotta-isles.bin ${buf.length} bytes, floor ${get(0, 100, 0)} air ${get(0, 101, 0)} ${get(0, 102, 0)} ${get(0, 103, 0)} ${get(1, 100, 1)} ${get(-1, 100, -1)}`)
