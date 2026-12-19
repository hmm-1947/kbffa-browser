import * as THREE from 'three'
import { BLOCK_DEFS } from '../common/blocks.js'
import { blockEntityGeometry } from '../common/mesher.js'
import { img } from '../common/textures.js'
import { playDoorSound, playSound } from '../common/sounds.js'
import { buildHorseModel, animateHorse } from './horse.js'

const COLORS = {
  0: '#000000', 1: '#0000aa', 2: '#00aa00', 3: '#00aaaa', 4: '#aa0000', 5: '#aa00aa', 6: '#ffaa00', 7: '#aaaaaa',
  8: '#555555', 9: '#5555ff', a: '#55ff55', b: '#55ffff', c: '#ff5555', d: '#ff55ff', e: '#ffff55', f: '#ffffff'
}
const SOUNDS = [
  [/wooden_button/, 'wood_button'],
  [/stone_button/, 'stone_button'],
  [/button|lever|click|dispenser/, 'ui_click'],
  [/piston|chest|wood/, 'wood_step'],
  [/pressure_plate/, 'pressure_plate'],
  [/teleport|portal|enderman/, 'teleport'],
  [/levelup|experience|note_block|chime|bell|amethyst|toast|firework|totem|beacon|player\.levelup/, 'chicken_egg'],
  [/arrow/, 'bow_hit'],
  [/hurt|damage/, 'player_hurt'],
  [/glass|stone|anvil|explode/, 'stone_break'],
  [/grass|slime|leaves/, 'grass_step']
]
const PARTICLE_COLOURS = { end_rod: 0xffffff, splash: 0x4f8cff, portal: 0x9040d0, note: 0x55ff55, poof: 0xdddddd, firework: 0xffd040, flame: 0xff8020, happy_villager: 0x40ff40, cloud: 0xffffff }
const MOBS = {
  minecart: [
    ['#464a50', 0.94, 0.16, 0.98, 0.12],
    ['#737982', 0.10, 0.42, 0.98, 0.36, 0, -0.42],
    ['#737982', 0.10, 0.42, 0.98, 0.36, 0, 0.42],
    ['#626872', 0.76, 0.42, 0.10, 0.36, -0.44],
    ['#626872', 0.76, 0.42, 0.10, 0.36, 0.44]
  ],
  villager: [['#5a3b28', 0.55, 1.3, 0.4, 0.65], ['#bd8b72', 0.5, 0.55, 0.5, 1.6], ['#9a6a52', 0.12, 0.25, 0.12, 1.45, 0.3]],
  zombie_villager: [['#4a3528', 0.55, 1.3, 0.4, 0.65], ['#5f8a4c', 0.5, 0.55, 0.5, 1.6]],
  zombie: [['#3b3d8f', 0.5, 0.75, 0.3, 0.37], ['#2a9a9a', 0.55, 0.7, 0.3, 1.1], ['#5f8a4c', 0.5, 0.5, 0.5, 1.7]],
  creeper: [['#4fae45', 0.5, 0.35, 0.7, 0.17], ['#5dbb50', 0.45, 0.75, 0.28, 0.72], ['#4fae45', 0.5, 0.5, 0.5, 1.35]],
  slime: [['#6fcf5f', 0.52, 0.52, 0.52, 0.26]],
  pig: [['#e9a2a0', 0.6, 0.5, 0.9, 0.55], ['#e9a2a0', 0.5, 0.5, 0.45, 0.75, 0.6], ['#c87f7d', 0.45, 0.35, 0.25, 0.18, 0.2]],
  armor_stand: [['#a8854f', 0.1, 1.4, 0.1, 0.7], ['#a8854f', 0.5, 0.1, 0.1, 1.35], ['#999999', 0.75, 0.06, 0.75, 0.03]]
}

export function drawStyled(g, text, x, y, size, base = '#ffffff') {
  let colour = base
  let bold = false
  for (let i = 0; i < text.length; i++) {
    const ch = text[i]
    if (ch === '\u00a7') {
      const code = text[++i]
      if (COLORS[code]) {
        colour = COLORS[code]
        bold = false
      } else if (code === 'l') bold = true
      else if (code === 'r') {
        colour = base
        bold = false
      }
      continue
    }
    g.font = `${bold ? 'bold ' : ''}${size}px monospace`
    g.fillStyle = '#222'
    g.fillText(ch, x + size / 10, y + size / 10)
    g.fillStyle = colour
    g.fillText(ch, x, y)
    x += g.measureText(ch).width
  }
}

const plain = (s) => s.replace(/\u00a7./g, '')

function textCanvas(text, size, background) {
  const lines = String(text).split('\n')
  const c = document.createElement('canvas')
  const g = c.getContext('2d')
  g.font = `${size}px monospace`
  c.width = Math.max(1, Math.ceil(Math.max(...lines.map((l) => g.measureText(plain(l)).width)) + size / 2))
  c.height = Math.ceil(lines.length * size * 1.15 + size / 4)
  if (background) {
    g.fillStyle = background
    g.fillRect(0, 0, c.width, c.height)
  }
  g.textBaseline = 'top'
  lines.forEach((l, i) => {
    g.font = `${size}px monospace`
    const w = g.measureText(plain(l)).width
    drawStyled(g, l, (c.width - w) / 2, i * size * 1.15 + size / 8, size)
  })
  return c
}

const quat = (r) => {
  if (Array.isArray(r) && r.length === 4) return new THREE.Quaternion(r[0], r[1], r[2], r[3]).normalize()
  if (r && r.axis) return new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(...r.axis).normalize(), r.angle || 0)
  return new THREE.Quaternion()
}

function transformOf(t) {
  const m = new THREE.Matrix4()
  if (Array.isArray(t) && t.length === 16) return m.set(...t)
  if (!t) return m
  const v = (a, d) => new THREE.Vector3(...(a || [d, d, d]))
  m.compose(v(t.translation, 0), quat(t.left_rotation), v(t.scale, 1))
  return m.multiply(new THREE.Matrix4().makeRotationFromQuaternion(quat(t.right_rotation)))
}

export class ParkourClient {
  constructor(scene, camera) {
    this.camera = camera
    this.group = new THREE.Group()
    scene.add(this.group)
    this.ents = new Map()
    this.distant = new Map()
    this.particles = []
    this.queue = []
    this.terrainOriginal = new Map()
    this.recentDoorSounds = []
    this.overlay = document.createElement('div')
    this.overlay.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:5'
    this.title = this.layer('top:36%')
    this.subtitle = this.layer('top:52%')
    this.actionbar = this.layer('bottom:calc(env(safe-area-inset-bottom, 0px) + 90px)')
    this.times = { in: 10, stay: 70, out: 20 }
    this.sub = ''
    document.body.appendChild(this.overlay)
    this.blockMaterial = null
    this.dot = new THREE.BoxGeometry(0.06, 0.06, 0.06)
    this.dotMaterials = new Map()
  }

  layer(pos) {
    const d = document.createElement('div')
    d.style.cssText = `position:absolute;left:0;right:0;${pos};display:flex;justify-content:center;transition:opacity .3s`
    this.overlay.appendChild(d)
    return d
  }

  show(el, text, size, ms) {
    clearTimeout(el.timer)
    el.replaceChildren(textCanvas(text, size))
    el.firstChild.style.maxWidth = '96vw'
    el.style.opacity = '1'
    el.timer = setTimeout(() => (el.style.opacity = '0'), ms)
  }

  reset() {
    this.queue.length = 0
    this.terrainOriginal.clear()
    this.fullSyncReady = false
    this.recentDoorSounds.length = 0
    for (const e of this.ents.values()) this.drop(e)
    this.ents.clear()
    this.distant.clear()
    for (const p of this.particles) this.group.remove(p.mesh)
    this.particles.length = 0
    for (const el of [this.title, this.subtitle, this.actionbar]) el.replaceChildren()
    this.sub = ''
  }

  receive(events, localId) {
    for (const ev of events || []) {
      if (ev.type.startsWith('pk_') && ev.type !== 'pk_tp' && (ev.to == null || ev.to === localId)) this.queue.push(ev)
    }
  }

  applyTerrain(world, base, playerPos, snapshotBlocks) {
    const changes = new Map()
    const authoritative = Array.isArray(snapshotBlocks)
    const worldId = (id) => id ? base + id : 0
    let initialSync = !this.fullSyncReady
    for (const ev of this.queue) {
      if (ev.type !== 'pk_sync' || ev.terrainApplied) continue
      initialSync ||= ev.extra.full === true
      if (!authoritative) {
        for (const [x, y, z, id] of ev.extra.blocks) {
          changes.set(`${x},${y},${z}`, [x, y, z, worldId(id)])
        }
      }
      ev.terrainApplied = true
    }
    if (authoritative) {
      // A later snapshot still carries every active change if a snapshot was
      // missed. A block disappearing from the diff restores its imported state.
      for (const [x, y, z, id] of snapshotBlocks) {
        const key = `${x},${y},${z}`
        const oldId = world.get(x, y, z)
        if (!this.terrainOriginal.has(key)) this.terrainOriginal.set(key, [x, y, z, oldId])
        changes.set(key, [x, y, z, worldId(id)])
      }
      for (const [key, original] of this.terrainOriginal) {
        if (changes.has(key)) continue
        changes.set(key, original)
        this.terrainOriginal.delete(key)
      }
    }
    for (const [x, y, z, nextId] of changes.values()) {
      const currentId = world.get(x, y, z)
      if (nextId === currentId) continue
      if (!initialSync) {
        const before = BLOCK_DEFS[currentId]
        const after = BLOCK_DEFS[nextId]
        if (after && before?.name === after.name && /_(?:door|trapdoor|fence_gate)$/.test(after.name)
          && (before.props?.open === 'true') !== (after.props?.open === 'true')) {
          this.doorSoundAt(x, after.props?.half === 'upper' ? y - 1 : y, z, after.props?.open === 'true', playerPos)
        }
      }
      world.set(x, y, z, nextId)
    }
  }

  doorSoundAt(x, y, z, open, pos) {
    const dist = Math.hypot(x + 0.5 - pos.x, y + 0.5 - pos.y, z + 0.5 - pos.z)
    if (dist >= 24) return
    const now = performance.now()
    this.recentDoorSounds = this.recentDoorSounds.filter(door => now - door.at < 180)
    if (this.recentDoorSounds.some(door => door.open === open && door.x === x && door.z === z && Math.abs(door.y - y) <= 1)) return
    this.recentDoorSounds.push({ x, y, z, open, at: now })
    playDoorSound(open, 0.8 * (1 - dist / 24))
  }

  flush(ctx) {
    for (const ev of this.queue.splice(0)) this.handle(ev.type, ev.extra, ctx)
  }

  handle(type, d, { base, local, chat, atlas, material }) {
    if (type === 'pk_sync') {
      this.atlas = atlas
      this.blockMaterial = material
      if (d.full) {
        this.fullSyncReady = true
        for (const e of this.ents.values()) this.drop(e)
        this.ents.clear()
        this.distant.clear()
      }
      for (const id of d.removed) {
        const e = this.ents.get(id)
        if (e) this.drop(e)
        this.ents.delete(id)
        this.distant.delete(id)
      }
      for (const s of d.ents) this.upsert(s, base)
    } else if (type === 'pk_chat') chat(d.text)
    else if (type === 'pk_sound') {
      const door = d.name.match(/(?:door|fence_gate)[_.](open|close)$/)
      if (door) {
        this.doorSoundAt(Math.floor(d.x), Math.floor(d.y), Math.floor(d.z), door[1] === 'open', local.pos)
        return
      }
      const hit = SOUNDS.find((s) => s[0].test(d.name))
      const dist = Math.hypot(d.x - local.pos.x, d.y - local.pos.y, d.z - local.pos.z)
      if (hit && dist < 32) playSound(hit[1], { volume: Math.min(1, d.vol) * 0.5, pitch: Math.max(0.5, Math.min(2, d.pitch || 1)) })
    } else if (type === 'pk_title') {
      const ms = (this.times.in + this.times.stay + this.times.out) * 50
      if (d.slot === 'times') this.times = d
      else if (d.slot === 'subtitle') {
        this.sub = d.text
        if (this.title.style.opacity === '1') this.show(this.subtitle, d.text, 24, ms)
      } else if (d.slot === 'title') {
        this.show(this.title, d.text, 48, ms)
        if (this.sub) this.show(this.subtitle, this.sub, 24, ms)
      } else if (d.slot === 'actionbar') this.show(this.actionbar, d.text, 18, 2000)
      else {
        this.title.replaceChildren()
        this.subtitle.replaceChildren()
        this.sub = ''
      }
    } else if (type === 'pk_particle') this.burst(d)
  }

  burst(d) {
    if (this.particles.length > 250) return
    const colour = PARTICLE_COLOURS[d.name] ?? 0xcccccc
    if (!this.dotMaterials.has(colour)) this.dotMaterials.set(colour, new THREE.MeshBasicMaterial({ color: colour }))
    for (let i = 0; i < Math.min(d.n, 12); i++) {
      const mesh = new THREE.Mesh(this.dot, this.dotMaterials.get(colour))
      mesh.position.set(d.x + (Math.random() - 0.5) * 0.4, d.y + (Math.random() - 0.5) * 0.4, d.z + (Math.random() - 0.5) * 0.4)
      this.group.add(mesh)
      this.particles.push({ mesh, life: 0.6 + Math.random() * 0.6 })
    }
  }

  drop(e) {
    this.group.remove(e.root)
    e.root.traverse((o) => {
      if (!o.isMesh) return
      o.geometry.dispose()
      if (o.userData.own) {
        o.material.map?.dispose()
        o.material.dispose()
      }
    })
  }

  quad(canvas, w, h) {
    const map = new THREE.CanvasTexture(canvas)
    map.magFilter = THREE.NearestFilter
    map.colorSpace = THREE.SRGBColorSpace
    const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ map, transparent: true, alphaTest: 0.05, side: THREE.DoubleSide }))
    m.userData.own = true
    return m
  }

  build(s, base) {
    const root = new THREE.Group()
    if (s.kind === 'block_display' && s.b && BLOCK_DEFS[base + s.b]) {
      const geo = blockEntityGeometry(this.atlas, base + s.b)
      if (geo) {
        const holder = new THREE.Group()
        holder.matrixAutoUpdate = false
        holder.add(new THREE.Mesh(geo, this.blockMaterial))
        root.add(holder)
      }
    } else if (s.kind === 'text_display' && s.text) {
      const bg = s.background === 0 ? null : 'rgba(0,0,0,0.25)'
      const canvas = textCanvas(s.text, 32, bg)
      const mesh = this.quad(canvas, (canvas.width / 32) * 0.22, (canvas.height / 32) * 0.22)
      mesh.position.y = (canvas.height / 32) * 0.11
      const holder = new THREE.Group()
      holder.matrixAutoUpdate = false
      holder.add(mesh)
      root.add(holder)
    } else if (/item_frame|painting/.test(s.kind)) {
      const c = document.createElement('canvas')
      c.width = c.height = 16
      const g = c.getContext('2d')
      g.fillStyle = s.kind === 'painting' ? '#4a3322' : '#8a6a42'
      g.fillRect(0, 0, 16, 16)
      const item = s.Item?.id?.replace('minecraft:', '')
      g.fillStyle = s.kind === 'painting' ? '#7d8f9a' : '#d6c59a'
      g.fillRect(2, 2, 12, 12)
      const picture = item && img('blocks', item)
      if (picture) g.drawImage(picture, 0, 0, picture.width, picture.width, 3, 3, 10, 10)
      if (s.kind !== 'painting' && s.Invisible) g.clearRect(0, 0, 2, 16)
      const size = s.kind === 'painting' ? 1 : 0.75
      const mesh = this.quad(c, size, size)
      const facing = s.facing ?? s.Facing ?? 3
      if (s.kind === 'painting') mesh.rotation.y = [0, -Math.PI / 2, Math.PI, Math.PI / 2][facing] || 0
      else if (facing < 2) mesh.rotation.x = Math.PI / 2
      else mesh.rotation.y = [Math.PI, 0, -Math.PI / 2, Math.PI / 2][facing - 2] || 0
      root.add(mesh)
    } else if (s.kind === 'horse') {
      root.add(buildHorseModel(s.Variant ?? 3))
    } else if (MOBS[s.kind]) {
      for (const [color, w, h, depth, y, z = 0, x = 0] of MOBS[s.kind]) {
        const mesh = new THREE.Mesh(new THREE.BoxGeometry(w, h, depth), new THREE.MeshBasicMaterial({ color }))
        mesh.userData.own = true
        mesh.position.set(x, y, z)
        root.add(mesh)
      }
    }
    if (s.name && (MOBS[s.kind] || s.kind === 'horse')) {
      const canvas = textCanvas(s.name, 32, 'rgba(0,0,0,0.25)')
      const tag = this.quad(canvas, (canvas.width / 32) * 0.22, (canvas.height / 32) * 0.22)
      tag.position.y = 2.3
      tag.userData.face = true
      root.add(tag)
    }
    return root
  }

  distanceToCamera([x, y, z]) {
    const p = this.camera.position
    return (p.x - x) ** 2 + (p.y - y) ** 2 + (p.z - z) ** 2
  }

  entityPosition(id) {
    return this.ents.get(id)?.root.position ?? null
  }

  upsert(s, base) {
    const old = this.ents.get(s.id)
    if (!old && this.distanceToCamera(s.pos) > 64 ** 2) {
      this.distant.set(s.id, s)
      return
    }
    this.distant.delete(s.id)
    const key = JSON.stringify([s.kind, s.b, s.text, s.Item?.id, s.facing, s.name, s.kind === 'horse' ? s.Variant : null])
    const ticks = Math.max(1, s.interpolation_duration || 0, s.teleport_duration || 0, MOBS[s.kind] || s.kind === 'horse' ? 2 : 0)
    const pos = new THREE.Vector3(...s.pos)
    const matrix = transformOf(s.transformation)
    let e = old
    if (!e || e.key !== key) {
      const root = this.build(s, base)
      root.position.copy(old ? old.root.position : pos)
      if (old) this.drop(old)
      this.group.add(root)
      e = { root, key, matrix: old ? old.matrix : matrix.clone() }
      this.ents.set(s.id, e)
    }
    e.state = s
    e.from = { pos: e.root.position.clone(), matrix: e.matrix.clone() }
    e.to = { pos, matrix }
    e.t = 0
    e.length = ticks * 0.05
    e.root.rotation.y = /item_frame|painting/.test(s.kind) ? 0 : (-s.rot[0] * Math.PI) / 180
    this.apply(e, e.matrix)
  }

  apply(e, matrix) {
    const holder = e.root.children[0]
    if (holder && holder.matrixAutoUpdate === false) {
      holder.matrix.copy(matrix)
      holder.matrixWorldNeedsUpdate = true
    }
  }

  update(dt, base) {
    let builds = 0
    for (const state of this.distant.values()) {
      if (this.distanceToCamera(state.pos) > 64 ** 2) continue
      this.upsert(state, base)
      if (++builds >= 8) break
    }
    for (const [id, e] of this.ents) {
      if (e.root.position.distanceToSquared(this.camera.position) > 100 ** 2 &&
          this.distanceToCamera(e.state.pos) > 100 ** 2) {
        this.distant.set(id, e.state)
        this.drop(e)
        this.ents.delete(id)
        continue
      }
      const oldX = e.root.position.x
      const oldZ = e.root.position.z
      if (e.t < 1) {
        e.t = Math.min(1, e.t + dt / e.length)
        e.root.position.lerpVectors(e.from.pos, e.to.pos, e.t)
        for (let i = 0; i < 16; i++) e.matrix.elements[i] = e.from.matrix.elements[i] + (e.to.matrix.elements[i] - e.from.matrix.elements[i]) * e.t
        this.apply(e, e.matrix)
      }
      e.root.visible = e.root.position.distanceToSquared(this.camera.position) < 76 ** 2
      if (!e.root.visible) continue
      if (e.state.kind === 'horse') {
        animateHorse(e.root.children[0], Math.hypot(e.root.position.x - oldX, e.root.position.z - oldZ), dt)
      }
      const billboard = e.state.billboard
      const yaw = Math.atan2(this.camera.position.x - e.root.position.x, this.camera.position.z - e.root.position.z)
      if (billboard === 'center' || billboard === 'vertical') e.root.rotation.y = yaw
      for (const child of e.root.children) {
        if (child.userData.face) child.rotation.y = yaw - e.root.rotation.y
      }
    }
    for (let i = this.particles.length - 1; i >= 0; i--) {
      const p = this.particles[i]
      p.life -= dt
      p.mesh.position.y += dt * 0.3
      if (p.life <= 0) {
        this.group.remove(p.mesh)
        this.particles.splice(i, 1)
      }
    }
  }
}
