import fs from 'node:fs'
import path from 'node:path'
import { chunkSections, readLevelDat, readRegion } from './anvil.mjs'
import { CONFIG } from '../src/common/config.js'
import { BLOCK_DEFS, ID } from '../src/common/blocks.js'

const [space, mushroom, oceanFile, speedwayFile, halloween] = process.argv.slice(2)
if (!halloween) throw new Error('Pass the Space world, Mushroom world, Ocean Works schematic, Speedway schematic, and Halloween world paths')

const blocks = {
  1: 'stone', 3: 'dirt', 5: 'oak_planks', 18: 'oak_leaves', 20: 'glass',
  42: 'iron_block', 50: 'glowstone', 95: 'glass', 100: 'red_mushroom_block',
  109: 'stone_bricks', 110: 'mycelium', 121: 'end_stone', 134: 'spruce_planks',
  138: 'sea_lantern', 139: 'cobblestone', 155: 'quartz_block', 160: 'glass',
  167: 'iron_block', 169: 'sea_lantern'
}
const colors = {
  35: { 0: 'white_wool', 1: 'orange_wool', 4: 'yellow_wool', 5: 'green_wool', 9: 'cyan_wool', 11: 'blue_wool', 14: 'red_wool', 15: 'black_wool' },
  159: { 0: 'white_terracotta', 1: 'orange_terracotta', 4: 'yellow_terracotta', 8: 'light_gray_terracotta', 12: 'brown_terracotta', 14: 'red_terracotta', 15: 'brown_terracotta' }
}
const slabs = ['smooth_stone', 'sandstone', 'oak_planks', 'cobblestone', 'bricks', 'stone_bricks', 'nether_bricks', 'quartz_block']
const { sx, sy, sz, ox, oz } = CONFIG.WORLD

function lowerTerrain(file, terrainTop, heightOffset, materials) {
  const runs = fs.readFileSync(new URL(file, import.meta.url))
  const data = new Uint8Array(sx * sy * sz)
  const layerSize = sx * sz
  const shift = heightOffset * layerSize
  const terrainEnd = (terrainTop + 1) * layerSize
  let start = 0
  for (let i = 0; i < runs.length && start < terrainEnd; i += 5) {
    const end = start + runs.readUInt32LE(i)
    const source = runs[i + 4]
    const replacement = materials[BLOCK_DEFS[source]?.name]
    const id = replacement === undefined ? source : ID[replacement] ?? 0
    if (id && end + shift > 0) {
      data.fill(id, Math.max(0, start + shift), Math.min(end, terrainEnd) + shift)
    }
    start = end
  }
  return data
}

function convert(slug, origin, visit, data = new Uint8Array(sx * sy * sz), skySpawn = null) {
  const index = (x, y, z) => (y * sz + z) * sx + x
  visit((x, y, z, id, metadata) => {
    if (!id || [63, 68, 166, 171].includes(id)) return
    const name = typeof id === 'string' ? id : colors[id]?.[metadata] ?? ({
      5: metadata === 1 ? 'spruce_planks' : 'oak_planks', 17: 'spruce_log',
      35: 'white_wool', 72: 'spruce_planks', 43: slabs[metadata & 7], 44: slabs[metadata & 7],
      159: 'terracotta', 168: ['prismarine', 'prismarine_bricks', 'dark_prismarine'][metadata]
    }[id] ?? blocks[id])
    if (!ID[name]) throw new Error(`Unsupported block ${id}:${metadata}`)
    x += ox - origin[0]
    y += 101 - origin[1]
    z += oz - origin[2]
    if (x >= 0 && x < sx && y >= 0 && y < sy && z >= 0 && z < sz) data[index(x, y, z)] = ID[name]
  })
  const spawnY = skySpawn?.y ?? 101
  if (skySpawn) {
    const { radius, base } = skySpawn
    const centerBlock = skySpawn.surface ? ID[skySpawn.surface] : data[index(ox, 100, oz)]
    for (let dz = -radius; dz <= radius; dz++) {
      for (let dx = -radius; dx <= radius; dx++) {
        if (dx * dx + dz * dz > radius * radius) continue
        const x = ox + dx
        const z = oz + dz
        data[index(x, spawnY - 1, z)] = data[index(x, 100, z)] || centerBlock
        if (dx * dx + dz * dz <= (radius - 1) ** 2) data[index(x, spawnY - 2, z)] = ID[base]
        if (data[index(x, spawnY, z)] || data[index(x, spawnY + 1, z)]) {
          throw new Error(`Obstructed sky platform for ${slug}`)
        }
      }
    }
  }
  if (!data[index(ox, spawnY - 1, oz)] || data[index(ox, spawnY, oz)] || data[index(ox, spawnY + 1, oz)]) {
    throw new Error(`Obstructed or unsupported spawn for ${slug}`)
  }
  const encoded = Buffer.allocUnsafe(data.length * 5)
  let offset = 0
  for (let start = 0; start < data.length;) {
    let end = start + 1
    while (end < data.length && data[end] === data[start]) end++
    encoded.writeUInt32LE(end - start, offset)
    encoded[offset + 4] = data[start]
    offset += 5
    start = end
  }
  fs.writeFileSync(new URL(`../public/maps/${slug}.bin`, import.meta.url), encoded.subarray(0, offset))
  console.log(slug, offset, 'bytes')
}

function world(directory, origin, put) {
  const region = path.join(directory, 'region')
  for (const file of fs.readdirSync(region).filter(name => name.endsWith('.mca'))) {
    for (const { nbt } of readRegion(path.join(region, file))) {
      const { xPos, zPos, Sections = [] } = nbt.Level
      if (Math.abs(xPos * 16 - origin[0]) > ox + 16 || Math.abs(zPos * 16 - origin[2]) > oz + 16) continue
      for (const section of Sections) {
        if (!section.Blocks) continue
        for (let i = 0; i < 4096; i++) {
          const metadata = (section.Data[i >> 1] >> ((i & 1) * 4)) & 15
          put(xPos * 16 + (i & 15), section.Y * 16 + (i >> 8), zPos * 16 + ((i >> 4) & 15), section.Blocks[i], metadata)
        }
      }
    }
  }
}

const spaceSpawn = [-182, 143, -821]
const mushroomSpawn = [-303, 74, 993]
convert('kb-space', spaceSpawn, put => world(space, spaceSpawn, put))
convert('kb-mushroom', mushroomSpawn, put => world(mushroom, mushroomSpawn, put),
  lowerTerrain('../server-rs/data/map.bin', 83, -16, {
    spruce_log: null, spruce_leaves: null, grass: 'mycelium', podzol: 'mycelium',
    dirt_path: 'dirt', granite: 'terracotta', stone_bricks: 'cobblestone',
    spruce_planks: 'red_mushroom_block', sea_lantern: 'glowstone'
  }))
function schematic(file, put) {
  const { Width, Length, Height, Blocks, Data } = readLevelDat(file)
  for (let y = 0; y < Height; y++) {
    for (let z = 0; z < Length; z++) {
      for (let x = 0; x < Width; x++) {
        const i = (y * Length + z) * Width + x
        put(x, y, z, Blocks[i], Data[i])
      }
    }
  }
}

const halloweenBlocks = {
  pale_oak_wood: 'birch_log', stripped_pale_oak_wood: 'stripped_oak_log',
  pale_oak_leaves: 'oak_leaves', muddy_mangrove_roots: 'mud', mangrove_roots: 'dark_oak_log',
  pale_moss_block: 'clay', moss_block: 'grass', creaking_heart: 'dark_oak_log',
  smooth_red_sandstone: 'cut_red_sandstone', red_sand: 'orange_terracotta',
  green_terracotta: 'green_wool', slime_block: 'green_wool', honey_block: 'honeycomb_block',
  bone_block: 'quartz_pillar', mushroom_stem: 'quartz_pillar', calcite: 'diorite',
  verdant_froglight: 'sea_lantern', lantern: 'glowstone', soul_lantern: 'sea_lantern',
  farmland: 'dirt', soul_soil: 'coarse_dirt', packed_mud: 'mud',
  carved_pumpkin: 'orange_wool', chiseled_tuff: 'chiseled_stone_bricks',
  deepslate: 'blackstone', cobbled_deepslate: 'blackstone', deepslate_iron_ore: 'blackstone',
  black_stained_glass: 'glass', red_stained_glass: 'glass', pointed_dripstone: 'brown_terracotta',
  anvil: 'iron_block', hopper: 'iron_block'
}

function modernWorld(directory, origin, put) {
  const region = path.join(directory, 'region')
  for (const file of fs.readdirSync(region).filter(name => name.endsWith('.mca'))) {
    for (const { nbt } of readRegion(path.join(region, file))) {
      const { xPos, zPos } = nbt
      if (Math.abs(xPos * 16 - origin[0]) > ox + 16 || Math.abs(zPos * 16 - origin[2]) > oz + 16) continue
      for (const section of chunkSections(nbt)) {
        const palette = section.palette.map(state => {
          const name = state.replace(/^minecraft:/, '').replace(/_(slab|stairs|fence|trapdoor|wall)$/, '')
          return halloweenBlocks[name] ?? (ID[name] ? name : ID[name + '_planks'] ? name + '_planks' : null)
        })
        for (let i = 0; i < 4096; i++) {
          const name = palette[section.idx?.[i] ?? 0]
          if (name) put(xPos * 16 + (i & 15), section.y * 16 + (i >> 8), zPos * 16 + ((i >> 4) & 15), name)
        }
      }
    }
  }
}

convert('ocean-works', [99, 36, 99], put => schematic(oceanFile, put), undefined,
  { y: 126, radius: 7, base: 'prismarine' })
convert('speedway', [76, 67, 73], put => {
  schematic(speedwayFile, (x, y, z, id, metadata) => {
    put(x, y, z, id, id === 35 && metadata === 15 ? 0 : metadata)
  })
})
const { SpawnX, SpawnY, SpawnZ } = readLevelDat(path.join(halloween, 'level.dat')).Data
const halloweenSpawn = [SpawnX, SpawnY, SpawnZ]
convert('halloween', halloweenSpawn, put => {
  modernWorld(halloween, halloweenSpawn, (x, y, z, name) => {
    const dx = x - SpawnX
    const dz = z - SpawnZ
    const oldSpawn = y >= SpawnY - 6 && y < SpawnY && Math.abs(dx) <= 5 && dz >= -5 && dz <= 4
    if (!oldSpawn) put(x, y, z, name)
  })
},
  lowerTerrain('../public/maps/red-desert.bin', 82, 6, {
    orange_terracotta: 'podzol', red_sandstone: 'mud', terracotta: 'coarse_dirt',
    acacia_log: 'birch_log', oak_planks: 'spruce_planks', hay_block: 'orange_terracotta',
    white_wool: 'orange_wool', green_wool: 'black_concrete'
  }), { y: 138, radius: 5, base: 'blackstone', surface: 'chiseled_stone_bricks' })
