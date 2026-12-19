import * as THREE from 'three'
import { BLOCK_DEFS, faceTexName } from './blocks.js'
import { OPACITY } from './light.js'

const g22 = (v) => Math.pow(v, 2.2)

// Minecraft's forest biome uses temperature 0.7 and downfall 0.8.  Its grass
// colour-map lookup resolves to sRGB #79C05A.  Store it in Three's working
// (linear) colour space because vertex colours are multiplied with the atlas.
const FOREST_GRASS_TINT = new THREE.Color().setRGB(
  0x79 / 255, 0xc0 / 255, 0x5a / 255, THREE.SRGBColorSpace
)

const tintCache = new Map()
const tintColour = (tint) => {
  if (tint === true) return FOREST_GRASS_TINT
  let c = tintCache.get(tint)
  if (!c) {
    c = new THREE.Color().setRGB(((tint >> 16) & 255) / 255, ((tint >> 8) & 255) / 255, (tint & 255) / 255, THREE.SRGBColorSpace)
    tintCache.set(tint, c)
  }
  return c
}

const FACES = [
  { d: [1, 0, 0], c: [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]], s: g22(0.6), f: 'side', adj: [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1]] },
  { d: [-1, 0, 0], c: [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]], s: g22(0.6), f: 'side', adj: [[0, 1, 0], [0, -1, 0], [0, 0, -1], [0, 0, 1]] },
  { d: [0, 1, 0], c: [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]], s: 1, f: 'top', adj: [[1, 0, 0], [-1, 0, 0], [0, 0, -1], [0, 0, 1]] },
  { d: [0, -1, 0], c: [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]], s: g22(0.5), f: 'bottom', adj: [[-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]] },
  { d: [0, 0, 1], c: [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]], s: g22(0.8), f: 'side', adj: [[-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0]] },
  { d: [0, 0, -1], c: [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]], s: g22(0.8), f: 'side', adj: [[0, 1, 0], [0, -1, 0], [1, 0, 0], [-1, 0, 0]] }
]

const curve = (l) => {
  const v = l / 15
  return v / (4 - 3 * v)
}
const notGamma = (x) => {
  const n = 1 - x
  return 1 - n * n * n * n
}
const LIGHT_TABLE = Array.from({ length: 16 }, (_, l) => {
  const c = Math.min(1, 10 / 255 + curve(l))
  return c + (notGamma(c) - c) * 0.5
})
const lightBrightness = (avg) => {
  const lo = Math.floor(avg)
  const hi = Math.min(15, lo + 1)
  return LIGHT_TABLE[lo] + (LIGHT_TABLE[hi] - LIGHT_TABLE[lo]) * (avg - lo)
}

// Lift shadows on exposed undersides and their rims without lighting nearby terrain.
function undersideMinimum(world, x, y, z, normalY) {
  if (!world?.light) return 0
  if (normalY < 0) return g22(0.42)
  if (normalY === 0 && !world.isSolid(x, y - 1, z)) return g22(0.34)
  return 0
}

const pickSide = (a, b, c) => {
  const axis = a[0] !== 0 ? 0 : a[1] !== 0 ? 1 : 2
  return a[axis] === (c[axis] ? 1 : -1) ? a : b
}

function vertexShade(world, face, x, y, z, corner) {
  if (!world) return 1
  const light = world.light
  const adj = face.adj
  const d = face.d
  const bx = x + d[0]
  const by = y + d[1]
  const bz = z + d[2]
  const a = pickSide(adj[0], adj[1], corner)
  const b = pickSide(adj[2], adj[3], corner)
  const shade = (px, py, pz) => (world.isSolid(px, py, pz) ? 0.2 : 1)
  const sky = (px, py, pz) => (light ? light.get(px, py, pz) : 15)
  const ax = bx + a[0]
  const ay = by + a[1]
  const az = bz + a[2]
  const cx = bx + b[0]
  const cy = by + b[1]
  const cz = bz + b[2]
  const shadeA = shade(ax, ay, az)
  const shadeB = shade(cx, cy, cz)
  const lightA = sky(ax, ay, az)
  const lightB = sky(cx, cy, cz)
  const translucentA = OPACITY[world.get(ax + d[0], ay + d[1], az + d[2])] < 15
  const translucentB = OPACITY[world.get(cx + d[0], cy + d[1], cz + d[2])] < 15
  let shadeC
  let lightC
  if (!translucentA && !translucentB) {
    const s0 = adj[0]
    shadeC = shade(bx + s0[0], by + s0[1], bz + s0[2])
    lightC = sky(bx + s0[0], by + s0[1], bz + s0[2])
  } else {
    shadeC = shade(ax + b[0], ay + b[1], az + b[2])
    lightC = sky(ax + b[0], ay + b[1], az + b[2])
  }
  const shadeCenter = shade(bx, by, bz)
  const lightCenter = sky(bx, by, bz)
  let n1 = lightA
  let n2 = lightB
  let n3 = lightC
  if (lightCenter > 2) {
    if (n1 === 0) n1 = lightCenter
    if (n2 === 0) n2 = lightCenter
    if (n3 === 0) n3 = lightCenter
  }
  const ao = (shadeA + shadeB + shadeC + shadeCenter) * 0.25
  return g22(ao * lightBrightness((n1 + n2 + n3 + lightCenter) * 0.25))
}

const quad = (idx, base, l, flip) => {
  if (l[0] + l[2] < l[1] + l[3]) idx.push(...(flip ? [1, 3, 2, 1, 0, 3] : [1, 2, 3, 1, 3, 0]).map((i) => base + i))
  else idx.push(...(flip ? [0, 2, 1, 0, 3, 2] : [0, 1, 2, 0, 2, 3]).map((i) => base + i))
}

const occludes = (world, x, y, z) => {
  const id = world.get(x, y, z)
  if (!id) return false
  if (!world.shapes) return world.isSolid(x, y, z)
  const s = world.shapes[id]
  return !!s && s.length === 6 && !s[0] && !s[1] && !s[2] && s[3] === 1 && s[4] === 1 && s[5] === 1 && !/glass|barrier/.test(BLOCK_DEFS[id]?.name)
}

const AXES = [[1, 2], [0, 2], [0, 1]]
const q = [0, 0, 0]

function smoothShade(world, x, y, z, n, p0, p1, p2) {
  const axis = n[0] ? 0 : n[1] ? 1 : 2
  const pa = axis === 0 ? p0 : axis === 1 ? p1 : p2
  const edge = n[axis] > 0 ? pa > 0.999 : pa < 0.001
  const bx = edge ? x + n[0] : x
  const by = edge ? y + n[1] : y
  const bz = edge ? z + n[2] : z
  const u = AXES[axis][0]
  const v = AXES[axis][1]
  const light = world.light
  const centre = light.get(bx, by, bz)
  const centreDark = edge && occludes(world, bx, by, bz) ? 0.2 : 1
  let s = u === 0 ? p0 : p1
  let t = v === 1 ? p1 : p2
  s = s < 0 ? 0 : s > 1 ? 1 : s
  t = t < 0 ? 0 : t > 1 ? 1 : t
  let total = 0
  for (let i = 0; i < 4; i++) {
    const su = i & 1 ? 1 : -1
    const sv = i & 2 ? 1 : -1
    const weight = (i & 1 ? s : 1 - s) * (i & 2 ? t : 1 - t)
    if (!weight) continue
    q[0] = bx; q[1] = by; q[2] = bz
    q[u] += su
    const ax = q[0], ay = q[1], az = q[2]
    const darkA = occludes(world, ax, ay, az)
    q[0] = bx; q[1] = by; q[2] = bz
    q[v] += sv
    const cx = q[0], cy = q[1], cz = q[2]
    const darkC = occludes(world, cx, cy, cz)
    let dx = ax, dy = ay, dz = az
    let darkD = darkA
    if (!darkA || !darkC) {
      q[u] += su
      dx = q[0]; dy = q[1]; dz = q[2]
      darkD = occludes(world, dx, dy, dz)
    }
    const l = (centre + (light.get(ax, ay, az) || centre) + (light.get(cx, cy, cz) || centre) + (light.get(dx, dy, dz) || centre)) / 4
    total += weight * (((darkA ? 0.2 : 1) + (darkC ? 0.2 : 1) + (darkD ? 0.2 : 1) + centreDark) / 4) * lightBrightness(l > 4 ? l : 4)
  }
  return g22(total)
}

function pushFace(out, atlas, id, face, x, y, z, textureName = faceTexName(id, face.f), tint = null, offset = 0, world = null) {
  const [u0, v0, u1, v1] = atlas.uv(textureName)
  const base = out.pos.length / 3
  const colour = tint ? tintColour(tint) : null
  const levels = []
  const minimum = undersideMinimum(world, x, y, z, face.d[1])
  for (const c of face.c) {
    const shade = Math.max(minimum, face.s * vertexShade(world, face, x, y, z, c))
    levels.push(shade)
    out.pos.push(
      x + c[0] + face.d[0] * offset,
      y + c[1] + face.d[1] * offset,
      z + c[2] + face.d[2] * offset
    )
    out.col.push(
      shade * (colour?.r ?? 1),
      shade * (colour?.g ?? 1),
      shade * (colour?.b ?? 1)
    )
  }
  out.uv.push(u0, v0, u1, v0, u1, v1, u0, v1)
  quad(out.idx, base, levels, false)
}

function toGeometry(out) {
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.Float32BufferAttribute(out.pos, 3))
  g.setAttribute('uv', new THREE.Float32BufferAttribute(out.uv, 2))
  g.setAttribute('color', new THREE.Float32BufferAttribute(out.col, 3))
  g.setIndex(out.idx)
  g.computeBoundingSphere()
  return g
}

const hidesFace = (neighbour, id) => {
  if (neighbour === 0) return false
  if (OPACITY[neighbour] >= 15) return true
  return neighbour === id
}

const MDIR = {
  north: [0, 0, -1], south: [0, 0, 1], west: [-1, 0, 0], east: [1, 0, 0], up: [0, 1, 0], down: [0, -1, 0]
}
const MCORNERS = {
  north: (f, t) => [[t[0], t[1], f[2]], [f[0], t[1], f[2]], [f[0], f[1], f[2]], [t[0], f[1], f[2]]],
  south: (f, t) => [[f[0], t[1], t[2]], [t[0], t[1], t[2]], [t[0], f[1], t[2]], [f[0], f[1], t[2]]],
  west: (f, t) => [[f[0], t[1], f[2]], [f[0], t[1], t[2]], [f[0], f[1], t[2]], [f[0], f[1], f[2]]],
  east: (f, t) => [[t[0], t[1], t[2]], [t[0], t[1], f[2]], [t[0], f[1], f[2]], [t[0], f[1], t[2]]],
  up: (f, t) => [[f[0], t[1], f[2]], [t[0], t[1], f[2]], [t[0], t[1], t[2]], [f[0], t[1], t[2]]],
  down: (f, t) => [[f[0], f[1], t[2]], [t[0], f[1], t[2]], [t[0], f[1], f[2]], [f[0], f[1], f[2]]]
}
const MUV = {
  north: (f, t) => [16 - t[0], 16 - t[1], 16 - f[0], 16 - f[1]],
  south: (f, t) => [f[0], 16 - t[1], t[0], 16 - f[1]],
  west: (f, t) => [f[2], 16 - t[1], t[2], 16 - f[1]],
  east: (f, t) => [16 - t[2], 16 - t[1], 16 - f[2], 16 - f[1]],
  up: (f, t) => [f[0], f[2], t[0], t[2]],
  down: (f, t) => [f[0], 16 - t[2], t[0], 16 - f[2]]
}
const rotAxis = (v, axis, deg, o) => {
  if (!deg) return v
  const a = (deg * Math.PI) / 180
  const c = Math.round(Math.cos(a) * 1e6) / 1e6
  const s = Math.round(Math.sin(a) * 1e6) / 1e6
  const x = v[0] - o[0], y = v[1] - o[1], z = v[2] - o[2]
  if (axis === 'x') return [x + o[0], y * c - z * s + o[1], y * s + z * c + o[2]]
  if (axis === 'y') return [x * c + z * s + o[0], y + o[1], -x * s + z * c + o[2]]
  return [x * c - y * s + o[0], x * s + y * c + o[1], z + o[2]]
}
const CENTER = [8, 8, 8]
const ZERO = [0, 0, 0]
const stateRot = (v, m, o = CENTER) => rotAxis(rotAxis(v, 'x', -m.x, o), 'y', -m.y, o)
const tintOf = (name) =>
  /water|bubble/.test(name) ? 0x3f76e4
    : /spruce_leaves/.test(name) ? 0x619961
      : /birch_leaves/.test(name) ? 0x80a755
        : /leaves|vine|lily_pad/.test(name) ? 0x48b518
          : /redstone_wire/.test(name) ? 0xc00000
            : 0x79c05a
const LIQUID_EL = (top) => [{ from: [0, 0, 0], to: [16, top, 16], shade: true, faces: Object.fromEntries(Object.keys(MDIR).map((d) => [d, { cull: d === 'up' && top === 16 ? 'up' : d }])) }]

const isPortalTexture = tex => tex === 'parkour_gateway' || tex === 'parkour_end_gateway'

const quadCache = new WeakMap()

function quadsOf(block, special, above) {
  let entry = quadCache.get(block)
  if (!entry) quadCache.set(block, (entry = []))
  const slot = above ? 1 : 0
  if (entry[slot]) return entry[slot]
  let models = block.models
  if (block.name === 'end_gateway' || block.name === 'end_portal') {
    const elements = LIQUID_EL(block.name === 'end_portal' ? 12 : 16)
    for (const face of Object.values(elements[0].faces)) face.tex = 'parkour_end_gateway'
    elements[0].shade = false
    models = [{ x: 0, y: 0, elements }]
  } else if (block.name === 'nether_portal') {
    const alongZ = block.props?.axis === 'z'
    const faces = alongZ ? { east: {}, west: {} } : { north: {}, south: {} }
    for (const face of Object.values(faces)) face.tex = 'parkour_gateway'
    const from = alongZ ? [7, 0, 0] : [0, 0, 7]
    const to = alongZ ? [9, 16, 16] : [16, 16, 9]
    models = [{ x: 0, y: 0, elements: [{ from, to, shade: false, faces }] }]
  }
  if (special) {
    const els = LIQUID_EL(above ? 16 : 14)
    for (const f of Object.values(els[0].faces)) { f.tex = block.tex; f.tint = block.tint ? 1 : 0 }
    models = [{ x: 0, y: 0, elements: els }]
  }
  const quads = []
  for (const m of models || []) {
    for (const e of m.elements) {
      for (const dir in e.faces) {
        const fc = e.faces[dir]
        let corners = MCORNERS[dir](e.from, e.to)
        if (e.rotation) corners = corners.map((c) => rotAxis(c, e.rotation.axis, e.rotation.angle, e.rotation.origin))
        const n = stateRot(MDIR[dir], m, ZERO).map(Math.round)
        const uv = fc.uv || MUV[dir](e.from, e.to)
        quads.push({
          p: corners.map((c) => stateRot(c, m).map((v) => v / 16)),
          n,
          cull: fc.cull,
          cd: fc.cull ? stateRot(MDIR[fc.cull], m, ZERO).map(Math.round) : null,
          dirShade: !e.shade ? 1 : n[1] > 0 ? 1 : n[1] < 0 ? g22(0.5) : n[2] ? g22(0.8) : g22(0.6),
          smooth: !isPortalTexture(fc.tex) && !e.rotation,
          tex: fc.tex,
          tint: fc.tint,
          tc: [[uv[0], uv[1]], [uv[2], uv[1]], [uv[2], uv[3]], [uv[0], uv[3]]],
          steps: ((fc.rot || 0) / 90) & 3
        })
      }
    }
  }
  return (entry[slot] = quads)
}

const levels = [0, 0, 0, 0]

function pushModel(out, atlas, world, block, id, x, y, z) {
  const above = block.special ? world.get(x, y + 1, z) : 0
  const quads = quadsOf(block, block.special, above && BLOCK_DEFS[above]?.special === block.special)
  let tint = null
  for (const f of quads) {
    if (f.cull) {
      const nb = world.get(x + f.cd[0], y + f.cd[1], z + f.cd[2])
      if (block.special ? nb && BLOCK_DEFS[nb]?.special === block.special && f.cull !== 'up' : hidesFace(nb, id)) continue
      if (block.special && nb && OPACITY[nb] >= 15) continue
    }
    const n = f.n
    const minimum = undersideMinimum(world, x, y, z, n[1])
    const smooth = f.smooth && world.light
    let flat = 1
    if (!smooth && !isPortalTexture(f.tex)) {
      const sky = world.light ? world.light.get(x, y, z) : 15
      flat = g22(lightBrightness(Math.max(sky, 4)))
    }
    const rect = atlas.uv(f.tex) || atlas.uv('stone')
    const col = f.tint ? (tint ??= tintColour(block.tint || tintOf(block.name))) : null
    const base = out.pos.length / 3
    for (let i = 0; i < 4; i++) {
      const c = f.p[i]
      out.pos.push(x + c[0], y + c[1], z + c[2])
      const shade = Math.max(minimum, f.dirShade * (smooth ? smoothShade(world, x, y, z, n, c[0], c[1], c[2]) : flat))
      levels[i] = shade
      if (col) out.col.push(shade * col.r, shade * col.g, shade * col.b)
      else out.col.push(shade, shade, shade)
      const t = f.tc[(i + f.steps) & 3]
      out.uv.push(rect[0] + (t[0] / 16) * (rect[2] - rect[0]), rect[3] - (t[1] / 16) * (rect[3] - rect[1]))
    }
    quad(out.idx, base, levels, true)
  }
}

export function outlineBoxes(world, id) {
  const full = [[0, 0, 0, 1, 1, 1]]
  const block = BLOCK_DEFS[id]
  if (block?.parkour && ['barrier', 'light', 'structure_void'].includes(block.name)) return []
  if (!world.shapes) return full
  const s = world.shapes[id]
  if (s) {
    const boxes = []
    for (let i = 0; i < s.length; i += 6) boxes.push([s[i], s[i + 1], s[i + 2], s[i + 3], Math.min(1, s[i + 4]), s[i + 5]])
    return boxes
  }
  if (!block || block.special) return []
  const lo = [1, 1, 1]
  const hi = [0, 0, 0]
  for (const m of block.models || []) {
    for (const e of m.elements) {
      for (const dir in e.faces) {
        for (let c of MCORNERS[dir](e.from, e.to)) {
          if (e.rotation) c = rotAxis(c, e.rotation.axis, e.rotation.angle, e.rotation.origin)
          c = stateRot(c, m)
          for (let i = 0; i < 3; i++) {
            lo[i] = Math.min(lo[i], Math.max(0, c[i] / 16))
            hi[i] = Math.max(hi[i], Math.min(1, c[i] / 16))
          }
        }
      }
    }
  }
  if (lo[0] > hi[0]) return full
  return [[...lo, ...hi.map((v, i) => Math.max(v, lo[i] + 1 / 64))]]
}

export function blockEntityGeometry(atlas, id) {
  const out = { pos: [], uv: [], col: [], idx: [] }
  const block = BLOCK_DEFS[id]
  const world = { get: () => 0, light: null }
  if (block.parkour) pushModel(out, atlas, world, block, id, 0, 0, 0)
  else for (const f of FACES) pushFace(out, atlas, id, f, 0, 0, 0)
  return out.idx.length ? toGeometry(out) : null
}

const isWater = (b) => !!b && (b.special === 'water' || b.special === 'bubble_column' || /^(kelp|kelp_plant|seagrass|tall_seagrass)$/.test(b.name) || b.props?.waterlogged === 'true')

const isLava = (b) => b?.special === 'lava'

function liquidCorner(world, x, y, z, matches) {
  let sum = 0
  let weight = 0
  for (let dz = -1; dz <= 0; dz++) {
    for (let dx = -1; dx <= 0; dx++) {
      const id = world.get(x + dx, y, z + dz)
      const block = BLOCK_DEFS[id]
      if (!matches(block)) {
        if (!world.isSolid(x + dx, y, z + dz)) weight++
        continue
      }
      if (matches(BLOCK_DEFS[world.get(x + dx, y + 1, z + dz)])) return 1
      const level = Number(block.props?.level ?? 0)
      if (level >= 8) return 1
      const height = (8 - level) / 9
      const influence = height >= 8 / 9 ? 10 : 1
      sum += height * influence
      weight += influence
    }
  }
  return weight ? sum / weight : 0
}

function pushLiquid(out, atlas, world, x, y, z, matches, tex, color) {
  const rect = atlas.uv(tex) || atlas.uv('stone')
  const tint = tintColour(color)
  const wet = (d) => matches(BLOCK_DEFS[world.get(x + d[0], y + d[1], z + d[2])])
  const heights = [liquidCorner(world, x, y, z, matches), liquidCorner(world, x + 1, y, z, matches),
    liquidCorner(world, x, y, z + 1, matches), liquidCorner(world, x + 1, y, z + 1, matches)]
  const sky = world.light ? world.light.get(x, y, z) : 15
  const light = g22(lightBrightness(Math.max(sky, 4)))
  for (const dir in MDIR) {
    const d = MDIR[dir]
    if (wet(d)) continue
    if (dir !== 'up' && OPACITY[world.get(x + d[0], y + d[1], z + d[2])] >= 15) continue
    const shade = light * (d[1] > 0 ? 1 : d[1] < 0 ? g22(0.5) : d[2] ? g22(0.8) : g22(0.6))
    const base = out.pos.length / 3
    for (const [cx, cy, cz] of MCORNERS[dir]([0, 0, 0], [1, 1, 1])) {
      const height = cy * heights[cx + 2 * cz]
      out.pos.push(x + cx, y + height, z + cz)
      out.col.push(shade * tint.r, shade * tint.g, shade * tint.b)
    }
    out.uv.push(rect[0], rect[3], rect[2], rect[3], rect[2], rect[1], rect[0], rect[1])
    out.idx.push(base, base + 2, base + 1, base, base + 3, base + 2)
  }
}

export function buildChunk(world, atlas, cx, cy, cz) {
  const out = { pos: [], uv: [], col: [], idx: [] }
  const liquid = { pos: [], uv: [], col: [], idx: [] }
  const x0 = cx * 16 - world.ox
  const y0 = cy * 16
  const z0 = cz * 16 - world.oz
  for (let y = y0; y < y0 + 16; y++) {
    for (let z = z0; z < z0 + 16; z++) {
      for (let x = x0; x < x0 + 16; x++) {
        const id = world.get(x, y, z)
        if (!id || !BLOCK_DEFS[id]) continue
        const block = BLOCK_DEFS[id]
        if (OPACITY[id] >= 15 && OPACITY[world.get(x + 1, y, z)] >= 15 && OPACITY[world.get(x - 1, y, z)] >= 15 && OPACITY[world.get(x, y + 1, z)] >= 15 && OPACITY[world.get(x, y - 1, z)] >= 15 && OPACITY[world.get(x, y, z + 1)] >= 15 && OPACITY[world.get(x, y, z - 1)] >= 15) continue
        if (block.parkour) {
          if (isWater(block)) pushLiquid(liquid, atlas, world, x, y, z, isWater, 'water_still', 0x3f76e4)
          if (isLava(block)) pushLiquid(out, atlas, world, x, y, z, isLava, 'lava_still', 0xffffff)
          else if (block.special !== 'water' && block.special !== 'bubble_column') pushModel(out, atlas, world, block, id, x, y, z)
          continue
        }
        for (const f of FACES) {
          if (hidesFace(world.get(x + f.d[0], y + f.d[1], z + f.d[2]), id)) continue
          // `tintindex: 0` in Minecraft's grass-block model applies to the
          // top face and to the side overlay, not to the dirt side itself.
          pushFace(out, atlas, id, f, x, y, z, undefined, block.tint && (block.tintAll || f.f === 'top') ? block.tint : null, 0, world)
          if (block.overlay?.[f.f]) {
            pushFace(out, atlas, id, f, x, y, z, block.overlay[f.f], block.tint, 0, world)
          }
        }
      }
    }
  }
  return out.idx.length || liquid.idx.length ? { out: pack(out), liquid: pack(liquid) } : null
}

export function mergeChunks(parts) {
  const list = [...parts.map((p) => p.out), ...parts.map((p) => p.liquid)]
  let verts = 0
  let indices = 0
  let solidCount = 0
  list.forEach((p, n) => {
    verts += p.pos.length / 3
    indices += p.idx.length
    if (n < parts.length) solidCount += p.idx.length
  })
  const pos = new Float32Array(verts * 3)
  const col = new Float32Array(verts * 3)
  const uv = new Float32Array(verts * 2)
  const idx = new Uint32Array(indices)
  let v = 0
  let at = 0
  for (const p of list) {
    pos.set(p.pos, v * 3)
    col.set(p.col, v * 3)
    uv.set(p.uv, v * 2)
    for (let i = 0; i < p.idx.length; i++) idx[at++] = p.idx[i] + v
    v += p.pos.length / 3
  }
  const geometry = new THREE.BufferGeometry()
  geometry.setAttribute('position', new THREE.BufferAttribute(pos, 3))
  geometry.setAttribute('uv', new THREE.BufferAttribute(uv, 2))
  geometry.setAttribute('color', new THREE.BufferAttribute(col, 3))
  geometry.setIndex(new THREE.BufferAttribute(idx, 1))
  geometry.computeBoundingSphere()
  if (indices > solidCount) {
    geometry.addGroup(0, solidCount, 0)
    geometry.addGroup(solidCount, indices - solidCount, 1)
    geometry.userData.liquid = true
  }
  return geometry
}

const pack = (p) => ({ pos: new Float32Array(p.pos), col: new Float32Array(p.col), uv: new Float32Array(p.uv), idx: new Uint32Array(p.idx) })

export function blockCubeGeometry(atlas, id) {
  const out = { pos: [], uv: [], col: [], idx: [] }
  const block = BLOCK_DEFS[id]
  for (const f of FACES) {
    pushFace(out, atlas, id, f, -0.5, -0.5, -0.5, undefined, block.tint && (block.tintAll || f.f === 'top') ? block.tint : null)
    if (block.overlay?.[f.f]) {
      pushFace(out, atlas, id, f, -0.5, -0.5, -0.5, block.overlay[f.f], block.tint, 0)
    }
  }
  return toGeometry(out)
}
