import * as THREE from 'three'
import { makeBitmapTextCanvas, textWidth } from '../common/bitmapfont.js'
import { inAdZone } from '../common/config.js'

const MIN_BOUNTY = 101
const copiesFor = (bounty) => bounty >= 2000 ? 20 : bounty >= 1000 ? 15 : bounty >= 500 ? 10 : 5
const POSTER_SIZE = 1
const RADIUS = 64
const EPS = 0.03
const DIRS = [[1, 0], [-1, 0], [0, 1], [0, -1]]
const ROT = [Math.PI / 2, -Math.PI / 2, 0, Math.PI]

function findCandidates(world, spawn, relaxed) {
  const cx = Math.floor(spawn.x)
  const cz = Math.floor(spawn.z)
  const yLow = relaxed ? 25 : 15
  const yHigh = relaxed ? 35 : 20
  const maxDist = relaxed ? RADIUS : 40
  const y0 = Math.max(0, Math.floor(spawn.y) - yLow)
  const y1 = Math.min(world.sy - 1, Math.floor(spawn.y) + yHigh)
  const gx0 = cx - RADIUS - 1
  const gz0 = cz - RADIUS - 1
  const GW = 2 * RADIUS + 3
  const GD = GW
  const GH = y1 - y0 + 1
  const solid = new Uint8Array(GW * GD * GH)
  const air = new Uint8Array(GW * GD * GH)
  let i = 0
  for (let y = y0; y <= y1; y++) {
    for (let z = gz0; z < gz0 + GD; z++) {
      for (let x = gx0; x < gx0 + GW; x++, i++) {
        const id = world.get(x, y, z)
        if (id === 0) air[i] = 1
        else if (world.isSolid(x, y, z)) solid[i] = 1
      }
    }
  }
  const out = []
  const layer = GW * GD
  for (let d = 0; d < 4; d++) {
    const [dx, dz] = DIRS[d]
    const step = dx + dz * GW
    const face = new Uint8Array(solid.length)
    for (let k = 0; k < solid.length; k++) if (solid[k] && air[k + step]) face[k] = 1
    for (let y = y0; y <= y1; y++) {
      for (let z = gz0 + 1; z < gz0 + GD - 1; z++) {
        for (let x = gx0 + 1; x < gx0 + GW - 1; x++) {
          const base = (y - y0) * layer + (z - gz0) * GW + (x - gx0)
          if (!face[base]) continue
          if (inAdZone(x, y, z)) continue
          const px = x + 0.5 + dx * (0.5 + EPS)
          const pz = z + 0.5 + dz * (0.5 + EPS)
          const py = y + 0.5
          const toX = spawn.x - px
          const toZ = spawn.z - pz
          if (!relaxed && toX * dx + toZ * dz <= 0) continue
          const dist = Math.hypot(toX, toZ)
          if (dist < 6 || dist > maxDist) continue
          out.push({ d, px, py, pz })
        }
      }
    }
  }
  return out
}

function pickSpots(cands, count) {
  if (!cands.length) return []
  const out = []
  const used = [0, 0, 0, 0]
  const minD = new Float64Array(cands.length).fill(Infinity)
  let next = cands.length >> 1
  while (out.length < count) {
    const c = cands[next]
    out.push(c)
    used[c.d]++
    for (let i = 0; i < cands.length; i++) {
      const o = cands[i]
      const dd = (o.px - c.px) ** 2 + (o.py - c.py) ** 2 + (o.pz - c.pz) ** 2
      if (dd < minD[i]) minD[i] = dd
    }
    let best = -1
    let bestScore = -1
    for (let i = 0; i < cands.length; i++) {
      const s = Math.sqrt(minD[i]) + (used[cands[i].d] === 0 ? 10 : 0)
      if (minD[i] > 0 && s > bestScore) { bestScore = s; best = i }
    }
    if (best < 0) break
    next = best
  }
  return out
}

const fitText = (text, maxW, maxScale, color) => {
  let scale = maxScale
  while (scale > 1 && textWidth(text, scale) > maxW) scale--
  const label = makeBitmapTextCanvas(text, scale, color, false)
  if (label.width <= maxW) return label
  const canvas = document.createElement('canvas')
  canvas.width = maxW
  canvas.height = label.height
  const context = canvas.getContext('2d')
  context.imageSmoothingEnabled = false
  context.drawImage(label, 0, 0, maxW, label.height)
  return canvas
}

const toDrawable = (image) => {
  if (!image) return null
  if (image.data && image.width && !image.getContext) {
    const c = document.createElement('canvas')
    c.width = image.width
    c.height = image.height
    c.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(image.data), image.width, image.height), 0, 0)
    return c
  }
  return image
}

const drawCoin = (g, x, y) => {
  g.fillStyle = '#8a5a00'
  g.fillRect(x + 2, y, 8, 12)
  g.fillRect(x, y + 2, 12, 8)
  g.fillRect(x + 1, y + 1, 10, 10)
  g.fillStyle = '#ffcc33'
  g.fillRect(x + 3, y + 1, 6, 10)
  g.fillRect(x + 1, y + 3, 10, 6)
  g.fillRect(x + 2, y + 2, 8, 8)
  g.fillStyle = '#fff09a'
  g.fillRect(x + 3, y + 3, 2, 2)
  g.fillStyle = '#b8860b'
  g.fillRect(x + 5, y + 4, 2, 4)
}

function drawPoster(name, bounty, skinImage) {
  const c = document.createElement('canvas')
  c.width = 96
  c.height = 128
  const g = c.getContext('2d')
  g.imageSmoothingEnabled = false
  g.fillStyle = '#3b2412'
  g.fillRect(0, 0, 96, 128)
  g.fillStyle = '#a9824c'
  g.fillRect(3, 3, 90, 122)
  g.fillStyle = '#e6c98e'
  g.fillRect(5, 5, 86, 118)
  const head = fitText('WANTED', 80, 2, '#8b1a1a')
  g.drawImage(head, Math.floor((96 - head.width) / 2), 9)
  const sub = fitText('DEAD OR ALIVE', 80, 1, '#5a3a1a')
  g.drawImage(sub, Math.floor((96 - sub.width) / 2), 28)
  g.fillStyle = '#3b2412'
  g.fillRect(21, 40, 54, 54)
  g.fillStyle = '#c69a6c'
  g.fillRect(24, 43, 48, 48)
  const skin = toDrawable(skinImage)
  if (skin && skin.width >= 48) {
    g.drawImage(skin, 8, 8, 8, 8, 24, 43, 48, 48)
    g.drawImage(skin, 40, 8, 8, 8, 24, 43, 48, 48)
  }
  const nm = fitText(name, 82, 1, '#3b2412')
  g.drawImage(nm, Math.floor((96 - nm.width) / 2), 98)
  const amount = fitText(String(bounty), 60, 2, '#7a1010')
  const total = 12 + 4 + amount.width
  const sx = Math.floor((96 - total) / 2)
  drawCoin(g, sx, 109)
  g.drawImage(amount, sx + 16, 109 + Math.floor((12 - amount.height) / 2))
  return c
}

export function createBountyPosters(scene, world) {
  let spots = []
  let spawn = null
  let candidates
  let relaxed = false
  let owners = []
  let meshes = []
  let textures = []
  let displayed = []
  const geometry = new THREE.PlaneGeometry(POSTER_SIZE, POSTER_SIZE)

  const clearMeshes = () => {
    for (const m of meshes) {
      scene.remove(m)
      m.material.dispose()
    }
    for (const t of textures) t.dispose()
    meshes = []
    textures = []
  }

  const setMap = (map, parkour) => {
    clearMeshes()
    displayed = []
    spots = []
    candidates = undefined
    relaxed = false
    spawn = parkour ? null : map?.spawn
  }

  const sync = (players, skinOf) => {
    if (!spawn) return
    const list = [...players]
      .filter((p) => !p.invisible && (p.stats?.bounty ?? 0) >= MIN_BOUNTY)
      .sort((a, b) => b.stats.bounty - a.stats.bounty || a.id - b.id)
      .map((p) => ({ id: p.id, name: p.name, bounty: p.stats.bounty, skin: skinOf(p) }))
    owners = []
    const most = list.reduce((m, p) => Math.max(m, copiesFor(p.bounty)), 0)
    for (let r = 0; r < most; r++) list.forEach((p, i) => { if (r < copiesFor(p.bounty)) owners.push(i) })
    const need = owners.length
    if (need > spots.length) {
      candidates ??= findCandidates(world, spawn, false)
      if (candidates.length < need && !relaxed) {
        relaxed = true
        candidates = findCandidates(world, spawn, true)
      }
      if (spots.length < candidates.length) spots = pickSpots(candidates, need)
    }
    if (list.length === displayed.length && list.every((p, i) => {
      const previous = displayed[i]
      return p.id === previous.id && p.name === previous.name && p.bounty === previous.bounty && p.skin === previous.skin
    })) return
    displayed = list
    clearMeshes()
    if (!list.length) return
    const tex = list.map((p) => {
      const t = new THREE.CanvasTexture(drawPoster(p.name, p.bounty, p.skin))
      t.magFilter = THREE.NearestFilter
      t.minFilter = THREE.NearestFilter
      t.generateMipmaps = false
      t.colorSpace = THREE.SRGBColorSpace
      textures.push(t)
      return t
    })
    const total = Math.min(spots.length, need)
    for (let i = 0; i < total; i++) {
      const s = spots[i]
      const mat = new THREE.MeshBasicMaterial({ map: tex[owners[i]], polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2 })
      const m = new THREE.Mesh(geometry, mat)
      m.position.set(s.px, s.py, s.pz)
      m.rotation.y = ROT[s.d]
      scene.add(m)
      meshes.push(m)
    }
  }

  return { setMap, sync }
}
