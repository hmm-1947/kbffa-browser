import { BLOCK_DEFS } from '../common/blocks.js'
import { EMISSION, OPACITY } from '../common/light.js'

let cached = null

export function loadParkour() {
  if (cached) return cached
  cached = (async () => {
    const [meta, blocks, bin, shp] = await Promise.all([
      fetch('/maps/parkour.json').then((r) => r.json()),
      fetch('/maps/parkour-blocks.json').then((r) => r.json()),
      fetch('/maps/parkour.bin').then((r) => r.arrayBuffer()),
      fetch('/maps/parkour-shapes.json').then((r) => r.json())
    ])
    const base = BLOCK_DEFS.length - 1
    const solid = new Uint8Array(65536)
    const shapes = new Array(65536).fill(null)
    const flags = new Uint16Array(65536)
    const full = [0, 0, 0, 1, 1, 1]
    for (let i = 1; i <= base; i++) shapes[i] = full
    for (let i = 1; i <= base; i++) solid[i] = 1
    blocks.states.forEach((s, i) => {
      if (!i) return
      const id = base + i
      BLOCK_DEFS[id] = { ...s, name: s.name, tex: s.tex || 'stone', parkour: true }
      solid[id] = s.solid
      const b = shp.boxes[i]
      shapes[id] = b === 1 ? full : b ? b : null
      flags[id] = shp.flags[i]
      OPACITY[id] = s.opaque ? 15 : /leaves/.test(s.name) ? 1 : 0
      if (s.name === 'lava') EMISSION[id] = 15
    })
    const openPassages = new Map([38, 39].map((y, i) => {
      const half = i ? 'upper' : 'lower'
      const state = `minecraft:iron_door[facing=east,half=${half},hinge=right,open=true,powered=false]`
      return [`-114,${y},935`, base + meta.palette.indexOf(state)]
    }))
    const [sx, sy, sz] = meta.size
    const runs = new DataView(bin)
    return {
      name: meta.name,
      parkour: true,
      base,
      meta,
      textures: blocks.textures,
      dims: { sx, sy, sz, ox: -meta.min[0], oz: -meta.min[2], solid, shapes, flags, openPassages },
      spawn: meta.spawn,
      build(world) {
        let at = 0
        const data = world.data
        for (let i = 0; i < runs.byteLength; i += 6) {
          const n = runs.getUint32(i, true)
          const id = runs.getUint16(i + 4, true)
          if (id) data.fill(base + id, at, at + n)
          at += n
        }
        world.markAll()
      }
    }
  })().catch(error => {
    cached = null
    throw error
  })
  return cached
}
