import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const maps = path.join(root, 'public', 'maps')
const blocks = JSON.parse(fs.readFileSync(path.join(maps, 'parkour-blocks.json'), 'utf8'))

const F = { CLIMB: 1, WATER: 2, LAVA: 4, SLIME: 8, HONEY: 16, ICE: 32, BLUE_ICE: 64, SOUL: 128, WEB: 256, BERRY: 512, BUBBLE_UP: 1024, BUBBLE_DOWN: 2048, HAY: 4096, SCAFFOLDING: 8192, SCAFFOLDING_BOTTOM: 16384 }
const r4 = (v) => Math.round(v * 10000) / 10000

const rotY = (b, deg) => {
  let [x0, y0, z0, x1, y1, z1] = b
  for (let i = 0; i < ((deg / 90) % 4 + 4) % 4; i++) {
    const nx0 = 1 - z1, nx1 = 1 - z0, nz0 = x0, nz1 = x1
    x0 = nx0; x1 = nx1; z0 = nz0; z1 = nz1
  }
  return [x0, y0, z0, x1, y1, z1]
}
const rotX = (b, deg) => {
  let [x0, y0, z0, x1, y1, z1] = b
  for (let i = 0; i < ((deg / 90) % 4 + 4) % 4; i++) {
    const ny0 = 1 - z1, ny1 = 1 - z0, nz0 = y0, nz1 = y1
    y0 = ny0; y1 = ny1; z0 = nz0; z1 = nz1
  }
  return [x0, y0, z0, x1, y1, z1]
}

const conn = (s, k) => s.props[k] === 'true' || s.props[k] === 'low' || s.props[k] === 'tall'

const fenceShape = (s, post, arm, h) => {
  const out = [[0.5 - post, 0, 0.5 - post, 0.5 + post, h, 0.5 + post]]
  if (conn(s, 'north')) out.push([0.5 - arm, 0, 0, 0.5 + arm, h, 0.5])
  if (conn(s, 'south')) out.push([0.5 - arm, 0, 0.5, 0.5 + arm, h, 1])
  if (conn(s, 'west')) out.push([0, 0, 0.5 - arm, 0.5, h, 0.5 + arm])
  if (conn(s, 'east')) out.push([0.5, 0, 0.5 - arm, 1, h, 0.5 + arm])
  return out
}

const shapeOf = (s) => {
  const n = s.name
  if (/_fence$/.test(n)) return fenceShape(s, 0.125, 0.125, 1.5)
  if (/_wall$/.test(n)) return fenceShape(s, 0.25, 0.1875, 1.5)
  if (/_fence_gate$/.test(n)) {
    if (s.props.open === 'true') return []
    return s.props.facing === 'east' || s.props.facing === 'west' ? [[0.375, 0, 0, 0.625, 1.5, 1]] : [[0, 0, 0.375, 1, 1.5, 0.625]]
  }
  if (n === 'iron_bars' || /glass_pane$/.test(n)) return fenceShape(s, 0.0625, 0.0625, 1)
  if (n === 'lily_pad') return [[0.0625, 0, 0.0625, 0.9375, 0.09375, 0.9375]]
  if (/_carpet$/.test(n)) return [[0, 0, 0, 1, 0.0625, 1]]
  if (n === 'ladder') {
    // A ladder has a three-pixel-deep collision surface, including its top edge.
    return [rotY([0, 0, 13 / 16, 1, 1, 1], s.models?.[0]?.y ?? 0)]
  }
  if (n === 'scaffolding') return []
  if (!s.solid) return []
  // These blocks collide as full cubes independently of their visual models.
  if (n === 'barrier' || n === 'red_mushroom_block' || n === 'brown_mushroom_block' || n === 'mushroom_stem') {
    return [[0, 0, 0, 1, 1, 1]]
  }
  if (!s.models || !s.models.length) return [[0, 0, 0, 1, 1, 1]]
  const out = []
  for (const m of s.models) {
    for (const e of m.elements) {
      let b = [e.from[0] / 16, e.from[1] / 16, e.from[2] / 16, e.to[0] / 16, e.to[1] / 16, e.to[2] / 16]
      if (m.x) b = rotX(b, m.x)
      if (m.y) b = rotY(b, m.y)
      out.push(b)
    }
  }
  return out
}

const flagsOf = (s) => {
  const n = s.name
  let f = 0
  if (n === 'ladder' || n === 'vine' || /(twisting|weeping)_vines|cave_vines/.test(n)) f |= F.CLIMB
  if (n === 'scaffolding') {
    f |= F.SCAFFOLDING
    if (s.props.bottom === 'true' && Number(s.props.distance) > 0) f |= F.SCAFFOLDING_BOTTOM
  }
  if (n === 'water' || n === 'bubble_column' || s.props.waterlogged === 'true' || /seagrass|kelp/.test(n)) f |= F.WATER
  if (n === 'bubble_column') f |= s.props.drag === 'false' ? F.BUBBLE_UP : F.BUBBLE_DOWN
  if (n === 'hay_block') f |= F.HAY
  if (n === 'lava') f |= F.LAVA
  if (n === 'slime_block') f |= F.SLIME
  if (n === 'honey_block') f |= F.HONEY
  if (n === 'ice' || n === 'packed_ice' || n === 'frosted_ice') f |= F.ICE
  if (n === 'blue_ice') f |= F.BLUE_ICE
  if (n === 'soul_sand' || n === 'soul_soil') f |= F.SOUL
  if (n === 'cobweb') f |= F.WEB
  if (n === 'sweet_berry_bush') f |= F.BERRY
  return f
}

const clean = (list) => {
  const seen = new Set()
  const out = []
  for (const b of list) {
    const r = b.map(r4)
    const k = r.join(',')
    if (r[3] - r[0] < 0.001 || r[4] - r[1] < 0.001 || r[5] - r[2] < 0.001 || seen.has(k)) continue
    seen.add(k)
    out.push(r)
  }
  return out
}

const boxes = []
const flags = []
let cubes = 0
let shaped = 0
blocks.states.forEach((s, id) => {
  if (id === 0 || !s) { boxes.push(0); flags.push(0); return }
  const list = clean(shapeOf(s))
  const full = list.length === 1 && list[0].every((v, i) => v === (i < 3 ? 0 : 1))
  if (!list.length) boxes.push(0)
  else if (full) { boxes.push(1); cubes++ }
  else { boxes.push(list.flat()); shaped++ }
  flags.push(flagsOf(s))
})
fs.writeFileSync(path.join(maps, 'parkour-shapes.json'), JSON.stringify({ boxes, flags }))
console.log('states', blocks.states.length, 'full', cubes, 'shaped', shaped)
