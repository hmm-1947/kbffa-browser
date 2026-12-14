import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const root = path.resolve(here, '..')
const mc = path.resolve(process.argv[2] || path.join(root, '.pkimport', 'mc', 'assets', 'minecraft'))
const meta = JSON.parse(fs.readFileSync(path.join(root, 'public', 'maps', 'parkour.json'), 'utf8'))
const texOut = path.join(root, 'public', 'textures', 'blocks')
const strip = (s) => s.replace(/^minecraft:/, '')
const jcache = new Map()
const readJson = (p) => {
  if (!jcache.has(p)) jcache.set(p, fs.existsSync(p) ? JSON.parse(fs.readFileSync(p, 'utf8')) : null)
  return jcache.get(p)
}
const mcache = new Map()
const loadModel = (ref) => {
  const name = strip(ref)
  if (mcache.has(name)) return mcache.get(name)
  const j = readJson(path.join(mc, 'models', name + '.json'))
  if (!j) { mcache.set(name, null); return null }
  const parent = j.parent ? loadModel(j.parent) : null
  const textures = { ...(parent ? parent.textures : {}), ...(j.textures || {}) }
  const elements = j.elements || (parent ? parent.elements : null) || []
  const m = { textures, elements, ambientocclusion: j.ambientocclusion ?? (parent ? parent.ambientocclusion : true) }
  mcache.set(name, m)
  return m
}
const resolveTex = (textures, t, depth = 0) => {
  if (t && typeof t === 'object') t = t.sprite
  if (!t || depth > 10) return null
  if (t.startsWith('#')) return resolveTex(textures, textures[t.slice(1)], depth + 1)
  return strip(t).replace(/^block\//, '')
}
const parseState = (key) => {
  const m = key.match(/^([^[]+)(?:\[(.*)\])?$/)
  const name = strip(m[1])
  const props = name === 'dispenser' ? { facing: 'north', triggered: 'false' } : {}
  if (/^(?:powered_|detector_|activator_)?rail$/.test(name)) {
    Object.assign(props, { shape: 'north_south', waterlogged: 'false' })
    if (name !== 'rail') props.powered = 'false'
  }
  if (m[2]) for (const kv of m[2].split(',')) { const [k, v] = kv.split('='); props[k] = v }
  return { name, props }
}
const matchCond = (cond, props) => {
  if (cond.OR) return cond.OR.some((c) => matchCond(c, props))
  if (cond.AND) return cond.AND.every((c) => matchCond(c, props))
  return Object.entries(cond).every(([k, v]) => String(v).split('|').includes(String(props[k])))
}
const pick = (v) => (Array.isArray(v) ? v[0] : v)
const texNeeded = new Set()
const SPECIAL = {
  water: { tex: 'water_still', tint: 0x3f76e4, liquid: true },
  lava: { tex: 'lava_still', liquid: true },
  bubble_column: { tex: 'water_still', tint: 0x3f76e4, liquid: true }
}
const PASS = new Set(['air', 'light', 'water', 'lava', 'bubble_column', 'structure_void', 'end_gateway', 'fire', 'soul_fire', 'redstone_wire', 'tripwire', 'short_grass', 'tall_grass', 'fern', 'large_fern', 'dead_bush', 'vine', 'sugar_cane', 'kelp', 'kelp_plant', 'seagrass', 'tall_seagrass', 'rail', 'powered_rail', 'detector_rail', 'activator_rail', 'lever', 'torch', 'wall_torch', 'redstone_torch', 'redstone_wall_torch', 'soul_torch', 'soul_wall_torch', 'cobweb', 'nether_portal', 'end_portal', 'weeping_vines', 'weeping_vines_plant', 'twisting_vines', 'twisting_vines_plant', 'warped_roots', 'crimson_roots', 'nether_sprouts', 'warped_fungus', 'crimson_fungus', 'brown_mushroom', 'red_mushroom', 'wheat', 'carrots', 'potatoes', 'beetroots', 'sweet_berry_bush', 'bamboo_sapling', 'glow_lichen', 'hanging_roots', 'spore_blossom', 'moving_piston', 'dandelion', 'poppy', 'blue_orchid', 'allium', 'azure_bluet', 'red_tulip', 'orange_tulip', 'white_tulip', 'pink_tulip', 'oxeye_daisy', 'cornflower', 'lily_of_the_valley', 'wither_rose', 'sunflower', 'lilac', 'rose_bush', 'peony', 'sea_pickle'])
const passable = (n) => PASS.has(n) || /(_sign|_banner|_pressure_plate|_button|_sapling|coral|coral_fan)$/.test(n)
const TRANSLUCENT = /(glass|ice|leaves|water|lava|slime|honey|barrier|light|bubble_column|spawner|beacon)/
const states = meta.palette.map((key, id) => {
  if (id === 0) return null
  const { name, props } = parseState(key)
  if (SPECIAL[name]) { texNeeded.add(SPECIAL[name].tex); return { name, props, special: name, solid: 0, opaque: 0, ...SPECIAL[name] } }
  const bs = readJson(path.join(mc, 'blockstates', name + '.json'))
  const refs = []
  if (bs && bs.variants) {
    const entry = Object.entries(bs.variants).find(([k]) => k === '' || k.split(',').every((kv) => { const [a, b] = kv.split('='); return props[a] === undefined || String(props[a]) === b }))
    if (entry) refs.push(pick(entry[1]))
  } else if (bs && bs.multipart) {
    const DEF = { up: 'true', north: 'true', south: 'true', east: 'true', west: 'true', down: 'true', age: '0', leaves: 'none', stage: '0' }
    const tryProps = (p) => bs.multipart.filter((part) => !part.when || matchCond(part.when, p)).map((part) => pick(part.apply))
    let got = tryProps(props)
    if (!got.length || !Object.keys(props).length) {
      const mush = /mushroom_block|mushroom_stem/.test(name)
      const p2 = { ...props }
      for (const [k, v] of Object.entries(DEF)) if (p2[k] === undefined && (mush || k === 'up' || k === 'age' || k === 'leaves' || k === 'stage')) p2[k] = v
      if (/_wall$/.test(name)) for (const k of ['north', 'south', 'east', 'west']) if (p2[k] === undefined) p2[k] = 'none'
      const alt = tryProps(p2)
      if (alt.length > got.length) got = alt
    }
    refs.push(...got)

  }
  const models = []
  for (const r of refs) {
    const m = loadModel(r.model)
    if (!m) continue
    const elements = m.elements.map((e) => {
      const faces = {}
      for (const [dir, f] of Object.entries(e.faces || {})) {
        const tex = resolveTex(m.textures, f.texture)
        if (!tex) continue
        texNeeded.add(tex)
        faces[dir] = { tex, uv: f.uv, cull: f.cullface, tint: f.tintindex !== undefined ? 1 : 0, rot: f.rotation || 0 }
      }
      return { from: e.from, to: e.to, rotation: e.rotation, shade: e.shade !== false, faces }
    })
    models.push({ x: r.x || 0, y: r.y || 0, uvlock: !!r.uvlock, elements })
  }
  const els = models.flatMap((m) => m.elements)
  const full = models.length === 1 && els.length === 1 && els[0].from.every((v) => v === 0) && els[0].to.every((v) => v === 16) && Object.keys(els[0].faces).length === 6
  return { name, props, models, full, solid: passable(name) ? 0 : 1, opaque: full && !TRANSLUCENT.test(name) ? 1 : 0 }
})
fs.mkdirSync(texOut, { recursive: true })
let copied = 0, missing = []
for (const t of texNeeded) {
  const dst = path.join(texOut, t + '.png')
  if (fs.existsSync(dst)) continue
  const srcPng = path.join(mc, 'textures', 'block', t + '.png')
  if (!fs.existsSync(srcPng)) { missing.push(t); continue }
  fs.mkdirSync(path.dirname(dst), { recursive: true })
  fs.copyFileSync(srcPng, dst)
  const mcm = srcPng + '.mcmeta'
  if (fs.existsSync(mcm)) fs.copyFileSync(mcm, dst + '.mcmeta')
  copied++
}
fs.writeFileSync(path.join(root, 'public', 'maps', 'parkour-blocks.json'), JSON.stringify({ textures: [...texNeeded].sort(), states }))
console.log('states', states.length - 1, 'textures', texNeeded.size, 'copied', copied, 'missing', missing.join(' '), 'nomodel', states.filter((s) => s && !s.special && !s.models.length).map((s) => s.name).filter((v, i, a) => a.indexOf(v) === i).join(' '))
