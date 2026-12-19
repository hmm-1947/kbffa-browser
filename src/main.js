import * as THREE from 'three'
import { CONFIG as C, BLOCK_CHOICES, BLOCK_PRICE, HOTBAR_DEFAULT } from './common/config.js'
import { BLOCK_DEFS, ID } from './common/blocks.js'
import { loadTextures, loadBlockTextures, buildAtlas, img, makeTexture } from './common/textures.js'
import { loadParkour } from './parkour/parkour.js'
import { ParkourClient } from './parkour/parkour-client.js'
import { Game } from './common/game.js'
import { loadArena } from './kbffa/arena.js'
import nik from './kbffa/nik.js'
import { buildChunk, mergeChunks, outlineBoxes, blockCubeGeometry } from './common/mesher.js'
import { extrudeSprite, buildPlayerModel, buildFirstPersonArm, vertexMaterial, setHurtOverlay } from './common/models.js'
import { Hud, maxGuiScale, blockIcon, itemIcon } from './common/hud.js'
import { applyLoadout, commitLoadout, onLoadout, defFor } from './kbffa/loadout.js'
import { KILL_MSG_PRICE, KILL_MSG_CATEGORIES, formatKillMsg } from './kbffa/killmsgs.js'
import { createBillboard } from './common/billboard.js'
import { createBountyPosters } from './kbffa/bounty-posters.js'
import { SkyLight } from './common/light.js'
import { createSkinPreview, readSkin, savedSkin, savedSkinName, saveSkin, skinTexture } from './common/skins.js'
import { mountServerListAd } from './common/serverad.js'
import { raycastBlocks, raycastOutline, shapeEdges } from './common/raycast.js'
import { overlapsSolid, playerBox } from './common/physics.js'
import { settings, saveSettings, resetSettings, DEFAULT_KEYBINDS, ACTION_LABELS, keyLabel, CHAT_POSITIONS } from './common/settings.js'
import { setPixelText, makeBitmapTextCanvas, textWidth, parseStyled, glyphsWidth, makeGlyphCanvas } from './common/bitmapfont.js'
import { playSound, playWaterSplash, getRecordingAudio } from './common/sounds.js'
import { createRecorder, SHORT_W, SHORT_H } from './common/recorder.js'
import { createDirector } from './kbffa/director.js'
import { setupAccount } from './common/account.js'
import { drawMenuPerch } from './common/menu-perch.js'
import { TabList, coffeeLink } from './common/tablist.js'
import { chatCompletion } from './common/chat-completion.js'
import { mountTouchControls } from './common/touch.js'

const lerp = (a, b, t) => a + (b - a) * t
const SNAPSHOT_STALL_MS = 2000
const RECONNECT_TIMEOUT_MS = 15000
const RESUME_TICKS = 2400 // Two minutes at 20 client ticks per second.
const NORMAL_INPUT_HISTORY = 60
const ARENA_EVENT_SUBTITLES = {
  jumpBoost: 'Everyone jumps higher.',
  splashArrows: 'Arrows knock back nearby players.',
  speedBoost: 'Everyone moves faster.',
  slowFalling: 'Everyone falls slower.',
  heavySticks: 'Sticks deal more knockback.',
  rapidDraw: 'Bows draw twice as fast.',
  superLaunchPlates: 'Launch plates send you higher.'
}
const encodeResumeMovement = (inputs) => {
  // Seven bytes per tick keeps the full reconnect window below the WebSocket limit.
  let bytes = ''
  for (const r of inputs) {
    const yaw = Math.round(r.yaw / (2 * Math.PI) * 65536) & 65535
    const flags = Number(r.jump) | Number(r.sneak) << 1 | Number(r.swim) << 2 |
      Number(r.sprint) << 3 | Number(r.stopSprint) << 4 | Number(r.toggleFlight) << 5
    bytes += String.fromCharCode(Math.round(r.fwd * 127) + 127, Math.round(r.strafe * 127) + 127,
      yaw & 255, yaw >> 8, Math.round(r.pitch / Math.PI * 254) + 127,
      flags, r.slot + r.spectatorSpeed * 9)
  }
  return btoa(bytes)
}
const QUIET_RECONNECT_MS = 10000
const lerpAngle = (a, b, t) => {
  let d = b - a
  while (d > Math.PI) d -= Math.PI * 2
  while (d < -Math.PI) d += Math.PI * 2
  return a + d * t
}

async function main() {
  const loadArenas = async (version = null) => [nik, ...await Promise.all([
    loadArena('red-desert', 'Red Desert', undefined, version),
    loadArena('kb-space', 'KB Space', undefined, version),
    loadArena('kb-mushroom', 'KB Mushroom', undefined, version),
    loadArena('ocean-works', 'Ocean Works', { y: 126 }, version),
    loadArena('speedway', 'Speedway', undefined, version),
    loadArena('halloween', 'Halloween', { y: 138 }, version),
    loadArena('turtle-isles', 'Turtle Isles', { y: 138 }, version),
    loadArena('terracotta-isles', 'Terracotta Isles', { x: 2.5, y: 151, z: -7.5 }, version)
  ])]
  let [arenas] = await Promise.all([loadArenas(), loadTextures()])
  applyLoadout()
  const arenaAtlas = buildAtlas()
  let atlas = arenaAtlas
  const game = new Game(nik)
  const local = game.addPlayer('Player')
  for (let i = 0; i < C.BOTS; i++) game.addPlayer(`Bot${i + 1}`, true)
  const world = game.world
  new SkyLight(world)
  world.fullBright = settings.fullBright

  const canvas = document.getElementById('c')
  const touchDevice = matchMedia('(pointer: coarse)').matches
  document.documentElement.classList.toggle('touch-device', touchDevice)
  document.addEventListener('click', (e) => {
    if (e.target.closest('button')) playSound('ui_click', { volume: 0.35 })
  })
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: false })
  const recorder = createRecorder(getRecordingAudio, () => joinedAdmin)
  const chaseCam = new THREE.PerspectiveCamera(70, SHORT_W / SHORT_H, 0.05, 600)
  let director = null
  let shortTarget = null
  let pendingTransition = null
  const QUALITY = [1, 0.8, 0.667, 0.5]
  let qIdx = 1
  try { qIdx = Math.min(QUALITY.length - 1, Math.max(0, Number(localStorage.getItem("kbffa-rec-q") ?? 1) | 0)) } catch {}
  let qInit = false
  let frameEma = 1 / 60
  let slowTime = 0
  let fastTime = 0
  const applyQuality = () => {
    recorder.setScale(QUALITY[qIdx])
    try { localStorage.setItem("kbffa-rec-q", String(qIdx)) } catch {}
  }
  const renderShort = (ex, ey, ez, d, dt) => {
    director ??= createDirector(world, raycastBlocks, C.VOID_Y)
    if (!qInit) {
      qInit = true
      frameEma = 1 / 60
      slowTime = fastTime = 0
      applyQuality()
    }
    frameEma += (dt - frameEma) * 0.05
    if (frameEma > 0.024) {
      slowTime += dt
      fastTime = 0
    } else if (frameEma < 0.0185) {
      fastTime += dt
      slowTime = 0
    } else slowTime = fastTime = 0
    if (slowTime > 1.2 && qIdx < QUALITY.length - 1) {
      qIdx++
      slowTime = 0
      applyQuality()
    } else if (fastTime > 30 && qIdx > 0) {
      qIdx--
      fastTime = 0
      applyQuality()
    }
    const size = recorder.size
    if (!shortTarget || shortTarget.width !== size.w) {
      shortTarget?.dispose()
      shortTarget = new THREE.WebGLRenderTarget(size.w, size.h, { samples: 0, depthBuffer: true })
      shortTarget.texture.colorSpace = THREE.SRGBColorSpace
    }
    const eye = local.eyeHeight()
    const studio = window.__studio?.view()
    const mine = game.pearls.filter((pr) => pr.owner === local.id)
    const foes = []
    for (const q of game.players.values()) {
      if (q !== local && q.alive && !q.spectator) foes.push({ id: q.id, x: q.pos.x, y: q.pos.y, z: q.pos.z })
    }
    const st = director.update(dt, studio || { x: ex, y: ey - eye, z: ez, dir: d, pearls: mine, foes, dead: !local.alive })
    if (!st) return
    if (st.respawn) recorder.fadeIn()
    if (st.transition) pendingTransition = st.transition
    if (!recorder.ready()) return
    chaseCam.position.set(st.pos.x + st.shakeX, st.pos.y + st.shakeY, st.pos.z + st.shakeZ)
    chaseCam.up.copy(st.up)
    chaseCam.lookAt(st.look)
    chaseCam.rotateZ(st.roll + st.rollShake)
    chaseCam.fov = st.fov
    chaseCam.updateProjectionMatrix()
    const was = localModel.group.visible
    if (st.body) localModel.group.position.set(st.body.x, st.body.y - 1, st.body.z)
    else localModel.group.position.set(ex, ey - eye, ez)
    localModel.group.visible = !studio
    renderer.setRenderTarget(shortTarget)
    renderer.render(scene, chaseCam)
    renderer.setRenderTarget(null)
    localModel.group.visible = was
    const transition = pendingTransition
    pendingTransition = null
    const sz = recorder.size
    recorder.capture((buf) => renderer.readRenderTargetPixelsAsync(shortTarget, 0, 0, sz.w, sz.h, buf), transition, st.fade)
  }
  const arenaPixelRatio = Math.min(devicePixelRatio, touchDevice ? 1.5 : 2)
  renderer.setPixelRatio(arenaPixelRatio)
  // Mip levels remove distant pixel shimmer; anisotropy keeps those mips
  // stable across ground surfaces viewed at a shallow angle.
  atlas.texture.anisotropy = Math.min(4, renderer.capabilities.getMaxAnisotropy())
  const scene = new THREE.Scene()
  scene.background = new THREE.Color().setRGB(0.47, 0.65, 1.0, THREE.SRGBColorSpace)
  const camera = new THREE.PerspectiveCamera(C.FOV, 1, 0.05, 600)
  camera.rotation.order = 'YXZ'
  scene.add(camera)
  const billboard = createBillboard(scene)
  let recPixelRatio = false
  const resize = () => {
    renderer.setSize(innerWidth, innerHeight, false)
    billboard.resize(innerWidth, innerHeight)
    camera.aspect = innerWidth / innerHeight
    camera.updateProjectionMatrix()
  }
  addEventListener('resize', resize)
  resize()

  const hud = new Hud(document.getElementById('hud'))
  const fpsCounter = document.getElementById('fpsCounter')
  const btnShowFps = document.getElementById('btnShowFps')
  const tabList = new TabList(document.getElementById('hud'))
  document.getElementById('serverCoffee').appendChild(coffeeLink())
  drawMenuPerch(document.getElementById('menuPerch'))
  document.getElementById('pauseCoffee').appendChild(coffeeLink())
  hud.setHotbarSwapHandler((a, b) => {
    const h = [...settings.hotbar]
    ;[h[a], h[b]] = [h[b], h[a]]
    commitLoadout(h)
    playSound('ui_click', { volume: 0.35 })
  })
  // The grass side overlay contains transparent pixels.  Discard them so its
  // grayscale RGB data never covers the dirt layer below it.
  const chunkMat = new THREE.MeshBasicMaterial({ map: atlas.texture, vertexColors: true, alphaTest: 0.5, side: THREE.FrontSide })
  const waterMat = new THREE.MeshBasicMaterial({ map: atlas.texture, vertexColors: true, transparent: true, opacity: 0.65, depthWrite: false, side: THREE.DoubleSide })
  const parkour = new ParkourClient(scene, camera)
  let animationTime = 0
  let animationFrame = 0
  const chunks = new Map()
  const parts = new Map()
  const staleRegions = new Set()
  const pending = new Map()
  let queue = []
  let queueFor = null
  let viewKey = ''
  let waiting = -1
  const PARKOUR_VIEW = 5
  const PARKOUR_VERTICAL_VIEW = 4
  const fog = new THREE.Fog(scene.background, 49, PARKOUR_VIEW * 16)
  let regionShift = 2
  const regionOf = (key) => key.split(',').map(v => v >> regionShift).join(',')
  const clearChunks = () => {
    for (const m of chunks.values()) {
      scene.remove(m)
      m.geometry.dispose()
    }
    chunks.clear()
    parts.clear()
    staleRegions.clear()
    queueFor = null
  }
  const syncChunks = () => {
    const dirty = world.dirty
    const far = !!game.map?.parkour
    if (scene.fog !== (far ? fog : null)) {
      scene.fog = far ? fog : null
      chunkMat.needsUpdate = waterMat.needsUpdate = true
    }
    const sx = (camera.position.x + world.ox) >> 4
    const sy = camera.position.y >> 4
    const sz = (camera.position.z + world.oz) >> 4
    const inView = (cx, cy, cz, pad = 0) => !far ||
      (Math.abs(cy - sy) <= PARKOUR_VERTICAL_VIEW + pad &&
        (cx - sx) ** 2 + (cz - sz) ** 2 <= (PARKOUR_VIEW + pad) ** 2)
    const regionInView = (key, pad = 1) => {
      const [x, y, z] = key.split(',').map(Number)
      const width = 1 << regionShift
      const center = (width - 1) / 2
      return inView(x * width + center, y * width + center, z * width + center, pad)
    }
    const view = far ? `${sx},${sy},${sz}` : 'arena'
    const moved = view !== viewKey
    if (moved) {
      viewKey = view
      for (const [region, mesh] of chunks) {
        mesh.visible = regionInView(region)
        if (!far || mesh.visible || regionInView(region, 5)) continue
        for (const key of parts.get(region).keys()) dirty.add(key)
        parts.delete(region)
        staleRegions.delete(region)
        chunks.delete(region)
        scene.remove(mesh)
        mesh.geometry.dispose()
      }
    }
    if (!dirty.size && !staleRegions.size) return
    if (queueFor !== dirty || moved || (!queue.length && dirty.size !== waiting)) {
      const px = (camera.position.x + world.ox) / 16, py = camera.position.y / 16, pz = (camera.position.z + world.oz) / 16
      queue = [...dirty].filter((k) => {
        const [a, b, c] = k.split(',').map(Number)
        return inView(a, b, c)
      }).map((k) => {
        const [a, b, c] = k.split(',')
        return [(a - px) ** 2 + (b - py) ** 2 + (c - pz) ** 2, k]
      }).sort((a, b) => b[0] - a[0]).map((e) => e[1])
      queueFor = dirty
      waiting = dirty.size - queue.length
      pending.clear()
      for (const k of queue) {
        const r = regionOf(k)
        pending.set(r, (pending.get(r) || 0) + 1)
      }
    }
    const start = performance.now()
    const chunkDeadline = start + (queue.length > 64 ? 5 : 3)
    const meshDeadline = chunkDeadline + 2
    while (queue.length && performance.now() < chunkDeadline) {
      const k = queue.pop()
      const left = regionOf(k)
      pending.set(left, pending.get(left) - 1)
      if (!dirty.delete(k)) continue
      const [cx, cy, cz] = k.split(',').map(Number)
      const data = buildChunk(world, atlas, cx, cy, cz)
      if (!data && !parts.has(regionOf(k))) continue
      const r = regionOf(k)
      let region = parts.get(r)
      if (!region) parts.set(r, (region = new Map()))
      if (data) region.set(k, data)
      else if (!region.delete(k)) continue
      staleRegions.add(r)
    }
    for (const r of staleRegions) {
      if (queue.length && pending.get(r) > 0 && chunks.has(r)) continue
      staleRegions.delete(r)
      const old = chunks.get(r)
      if (old) {
        scene.remove(old)
        old.geometry.dispose()
        chunks.delete(r)
      }
      const region = parts.get(r)
      if (region?.size) {
        const g = mergeChunks([...region.values()])
        const m = new THREE.Mesh(g, g.userData.liquid ? [chunkMat, waterMat] : chunkMat)
        m.matrixAutoUpdate = false
        m.visible = regionInView(r)
        scene.add(m)
        chunks.set(r, m)
      }
      if (performance.now() > meshDeadline) break
    }
  }

  const plateGeo = new THREE.BoxGeometry(0.875, 0.0625, 0.875)
  const plateMat = new THREE.MeshBasicMaterial({ map: makeTexture('blocks', 'gold_block') })
  const plateMeshes = new Map()
  const syncPlates = () => {
    for (const pl of game.plates) {
      if (plateMeshes.has(pl)) continue
      const m = new THREE.Mesh(plateGeo, plateMat)
      m.position.set(pl.x + 0.5, pl.y + 0.03125, pl.z + 0.5)
      scene.add(m)
      plateMeshes.set(pl, m)
    }
    for (const [pl, m] of plateMeshes) {
      if (!game.plates.includes(pl)) {
        scene.remove(m)
        plateMeshes.delete(pl)
      }
    }
  }

  const spriteMat = vertexMaterial()
  const arrowGeo = extrudeSprite(img('items', 'arrow'))
  const pearlTex = makeTexture('items', 'ender_pearl')
  const projMeshes = new Map()
  const syncProjectiles = (alpha) => {
    const live = new Set([...game.arrows, ...game.pearls])
    for (const [p, m] of projMeshes) {
      if (!live.has(p)) {
        scene.remove(m)
        projMeshes.delete(p)
      }
    }
    for (const a of game.arrows) {
      let m = projMeshes.get(a)
      if (!m) {
        m = new THREE.Group()
        const inner = new THREE.Mesh(arrowGeo, spriteMat)
        inner.rotation.z = -Math.PI / 4
        inner.scale.setScalar(0.9)
        m.add(inner)
        scene.add(m)
        projMeshes.set(a, m)
      }
      m.position.set(lerp(a.prev.x, a.pos.x, alpha), lerp(a.prev.y, a.pos.y, alpha), lerp(a.prev.z, a.pos.z, alpha))
      // The Rust server's snapshot has no `dir` field (the Node server and
      // offline Game do). Derive it from velocity; stuck arrows have zero
      // velocity, so keep the last known direction on the entity (entity
      // identity is preserved across snapshots by syncEntities).
      const vs = Math.hypot(a.vel.x, a.vel.y, a.vel.z)
      if (vs > 1e-6) a.dir = { x: a.vel.x / vs, y: a.vel.y / vs, z: a.vel.z / vs }
      else if (!a.dir) a.dir = { x: 1, y: 0, z: 0 }
      m.quaternion.setFromUnitVectors(new THREE.Vector3(1, 0, 0), new THREE.Vector3(a.dir.x, a.dir.y, a.dir.z))
    }
    for (const p of game.pearls) {
      let m = projMeshes.get(p)
      if (!m) {
        m = new THREE.Sprite(new THREE.SpriteMaterial({ map: pearlTex }))
        m.scale.setScalar(0.3)
        scene.add(m)
        projMeshes.set(p, m)
      }
      m.position.set(lerp(p.prev.x, p.pos.x, alpha), lerp(p.prev.y, p.pos.y, alpha), lerp(p.prev.z, p.pos.z, alpha))
    }
  }

  const skin = makeTexture('entity', 'steve')
  let customSkin = savedSkin()
  let localSkinTexture = skinTexture(customSkin, skin.image)
  if (!localSkinTexture) customSkin = null
  const models = new Map()
  let perspective = 0
  const localModel = buildPlayerModel(localSkinTexture || skin)
  let renderedEyeHeight = 1.62
  localModel.group.visible = false
  scene.add(localModel.group)

  const makeNameSprite = (name) => {
    const styled = name.includes('\u00a7')
    const cvs = styled ? makeGlyphCanvas(parseStyled(name)) : makeBitmapTextCanvas(name, 2, '#ffffff')
    const tex = new THREE.CanvasTexture(cvs)
    tex.magFilter = THREE.NearestFilter
    tex.minFilter = THREE.NearestFilter
    tex.generateMipmaps = false
    tex.colorSpace = THREE.SRGBColorSpace
    tex.needsUpdate = true
    const mat = new THREE.SpriteMaterial({ map: tex, depthTest: true, depthWrite: false, sizeAttenuation: true })
    const sprite = new THREE.Sprite(mat)
    const scale = styled ? 0.026 : 0.013
    sprite.scale.set(cvs.width * scale, cvs.height * scale, 1)
    sprite.renderOrder = 999
    return sprite
  }
  let flameTexture = null
  let flameMaterial = null
  const syncPlayerFlames = (model, player) => {
    const burning = player.alive && player.burning
    if (!burning) {
      if (model.flames) model.flames.visible = false
      return
    }
    if (!flameMaterial) {
      const frames = img('blocks', 'fire_0')
      if (!frames) return
      flameTexture = makeTexture('blocks', 'fire_0')
      flameTexture.repeat.y = frames.width / frames.height
      flameMaterial = new THREE.SpriteMaterial({ map: flameTexture, transparent: true, depthWrite: false })
    }
    if (!model.flames) {
      model.flames = new THREE.Sprite(flameMaterial)
      model.flames.position.y = 0.65
      model.flames.scale.set(1.3, 1.3, 1)
      model.group.add(model.flames)
    }
    model.flames.visible = true
  }
  const bountyPosters = createBountyPosters(scene, world)
  const skinImageOf = (p) => (p === local ? localSkinTexture || skin : models.get(p.id)?.mat.map || skin)?.image || null
  const syncPlayers = (alpha, dt, localAlpha) => {
    for (const [id, m] of models) {
      if (!game.players.has(id)) {
        scene.remove(m.group)
        if (m.mat.map !== skin) m.mat.map.dispose()
        if (m.heldMesh) m.armR.remove(m.heldMesh)
        m.group.traverse(child => { if (child.isMesh) child.geometry.dispose() })
        m.mat.dispose()
        m.overlay.dispose()
        m.nameTag.material.map.dispose()
        m.nameTag.material.dispose()
        models.delete(id)
      }
    }
    for (const p of game.players.values()) {
      const self = p === local
      const blend = self ? localAlpha : alpha
      if (self && perspective === 0 && !recorder.active) continue
      let m = self ? localModel : models.get(p.id)
      if (!m) {
        const botSkin = p.isBot ? `bot_${p.name.toLowerCase()}` : null
        const texture = botSkin && img('entity', botSkin) ? makeTexture('entity', botSkin) : skin
        m = buildPlayerModel(texture)
        scene.add(m.group)
        models.set(p.id, m)
        m.lx = p.pos.x
        m.lz = p.pos.z
        m.nameTagText = p.displayName || p.name
        m.nameTag = makeNameSprite(m.nameTagText)
        m.nameTag.position.y = 2.02
        m.group.add(m.nameTag)
      }
      if (!self && m.nameTagText !== (p.displayName || p.name)) {
        m.group.remove(m.nameTag)
        m.nameTag.material.map.dispose()
        m.nameTag.material.dispose()
        m.nameTagText = p.displayName || p.name
        m.nameTag = makeNameSprite(m.nameTagText)
        m.nameTag.position.y = 2.02
        m.group.add(m.nameTag)
      }
      m.group.visible = p.alive
      syncPlayerFlames(m, p)
      if (!self && p.skinRevision && m.skinRevision !== p.skinRevision &&
          (m.skinRequested !== p.skinRevision || performance.now() - m.skinRequestedAt > 3000) &&
          socket?.readyState === WebSocket.OPEN) {
        socket.send(JSON.stringify({ type: 'get_skin', playerId: p.id }))
        m.skinRequested = p.skinRevision
        m.skinRequestedAt = performance.now()
      }
      const x = lerp(p.prev.x, p.pos.x, blend)
      const y = lerp(p.prev.y, p.pos.y, blend)
      const z = lerp(p.prev.z, p.pos.z, blend)
      m.group.position.set(x, y, z)
      const viewYaw = self && online ? p.yaw : lerpAngle(p.prevYaw, p.yaw, blend)
      if (self) {
        m.group.rotation.y = -viewYaw
        m.head.rotation.y = 0
      } else {
        if (m.bodyYaw === undefined || m.lookEpoch !== p.movementEpoch) m.bodyYaw = viewYaw
        m.lookEpoch = p.movementEpoch
        m.bodyYaw = lerpAngle(m.bodyYaw, viewYaw, 1 - Math.exp(-12 * dt))
        const headTurn = THREE.MathUtils.clamp(lerpAngle(m.bodyYaw, viewYaw, 1) - m.bodyYaw, -1.05, 1.05)
        m.bodyYaw = viewYaw - headTurn
        m.group.rotation.y = -m.bodyYaw
        m.head.rotation.y = -headTurn
      }
      m.head.rotation.x = self && online ? p.pitch : lerp(p.prevPitch, p.pitch, blend)
      const speed = Math.min(Math.hypot(x - m.lx, z - m.lz) / Math.max(dt, 0.001), 40)
      m.lx = x
      m.lz = z
      m.amp += (Math.min(speed / 5, 1) - m.amp) * (1 - Math.pow(0.6, Math.min(dt, 0.1) * 20))
      const limb = Math.min(m.amp, 1)
      m.walk += limb * Math.min(dt, 0.1) * 20 * 0.6662
      const sw = Math.cos(m.walk) * limb
      const s = m.scale
      m.head.position.y = 24 * s
      m.head.position.z = 0
      m.body.position.y = 24 * s
      m.legR.position.z = 0
      m.legL.position.z = 0
      m.armR.position.set(-5 * s, 22 * s, 0)
      m.armL.position.set(5 * s, 22 * s, 0)
      syncHeldItem(m, p)
      m.body.rotation.x = 0
      m.body.rotation.y = 0
      m.armR.rotation.y = m.armL.rotation.y = 0
      m.armR.rotation.z = m.armL.rotation.z = 0
      m.legR.rotation.x = sw * 1.4
      m.legL.rotation.x = -sw * 1.4
      m.armR.rotation.x = m.heldMesh ? -sw * 0.5 - Math.PI / 10 : -sw
      m.armL.rotation.x = sw
      if (p.minecart || p.horse) {
        m.head.position.y -= 7 * s
        m.body.position.y -= 7 * s
        m.legR.position.y = m.legL.position.y = 5 * s
        m.armR.position.y -= 7 * s
        m.armL.position.y -= 7 * s
        m.legR.rotation.x = m.legL.rotation.x = -Math.PI / 2
        m.armR.rotation.x = m.armL.rotation.x = -0.4
      } else {
        m.legR.position.y = m.legL.position.y = 12 * s
      }
      const swimming = p.swimming
      m.pose.rotation.x = swimming ? Math.PI / 2 : 0
      m.pose.position.y = swimming ? 0.32 : 0
      if (swimming) {
        m.swimPhase = (m.swimPhase || 0) + Math.min(dt, 0.1) * 8
        const paddle = Math.sin(m.swimPhase)
        const kick = Math.cos(m.swimPhase)
        m.body.rotation.x = -0.28
        m.head.rotation.x -= Math.PI / 2 - 0.12
        m.armR.rotation.x = -1.15 + paddle * 0.72
        m.armL.rotation.x = -1.15 - paddle * 0.72
        m.armR.rotation.z = -0.16
        m.armL.rotation.z = 0.16
        m.legR.rotation.x = kick * 0.78
        m.legL.rotation.x = -kick * 0.78
      }
      if (p.bowTicks >= 0 && m.heldKey.startsWith('bow')) {
        m.armR.rotation.x = m.armL.rotation.x = -Math.PI / 2 + m.head.rotation.x
        m.armR.rotation.y = -0.12
        m.armL.rotation.y = -0.55
      }
      const crouchTarget = p.sneaking ? 1 : 0
      const crouch = m.crouch = lerp(m.crouch ?? crouchTarget, crouchTarget, 1 - Math.exp(-22 * dt))
      const crouchOffset = crouch * s
      m.body.rotation.x += 0.48 * crouch
      m.armR.rotation.x += 0.3 * crouch
      m.armL.rotation.x += 0.3 * crouch
      m.legR.position.z = m.legL.position.z = -3 * crouchOffset
      m.head.position.z = 2 * crouchOffset
      m.head.position.y -= 4 * crouchOffset
      m.body.position.y -= 3 * crouchOffset
      m.armR.position.y -= 3 * crouchOffset
      m.armL.position.y -= 3 * crouchOffset
      if (m.nameTag) m.nameTag.position.y = 2.02 - 4 * crouchOffset
      // Port of HumanoidModel.setupAttackAnimation's normal "whack" pose.
      // Attack time is replicated by the server, so every observer sees the
      // same torso turn and right-arm swing.
      const attackTime = Math.max(0, Math.min(1, (game.time + alpha - p.swingTick) / 6))
      if (attackTime > 0 && attackTime < 1) {
        const bodyYaw = Math.sin(Math.sqrt(attackTime) * Math.PI * 2) * 0.2
        m.body.rotation.y = bodyYaw
        m.armR.position.z = Math.sin(bodyYaw) * 5 * s
        m.armR.position.x = -Math.cos(bodyYaw) * 5 * s
        m.armL.position.z = -Math.sin(bodyYaw) * 5 * s
        m.armL.position.x = Math.cos(bodyYaw) * 5 * s
        m.armR.rotation.y += bodyYaw * 2
        m.armL.rotation.y += bodyYaw
        const swing = 1 - Math.pow(1 - attackTime, 4)
        const aa = Math.sin(swing * Math.PI)
        const bb = Math.sin(attackTime * Math.PI) * -(m.head.rotation.x - 0.7) * 0.75
        m.armR.rotation.x -= aa * 1.2 + bb
        m.armR.rotation.z -= Math.sin(attackTime * Math.PI) * 0.4
      }
      setHurtOverlay(m, p.hurtAnim > 0)
    }
  }

  const D2R = Math.PI / 180
  const M4 = THREE.Matrix4
  const mt = (x, y, z) => new M4().makeTranslation(x, y, z)
  const mrx = (d) => new M4().makeRotationX(d * D2R)
  const mry = (d) => new M4().makeRotationY(d * D2R)
  const mrz = (d) => new M4().makeRotationZ(d * D2R)
  const msc = (x, y, z) => new M4().makeScale(x, y, z)
  const chain = (...ms) => ms.reduce((a, b) => a.multiply(b), new M4())
  const display = (t, r, s) => chain(mt(t[0] / 16, t[1] / 16, t[2] / 16), mrx(r[0]), mry(r[1]), mrz(r[2]), msc(s, s, s))

  const handScene = new THREE.Scene()
  const handCamera = new THREE.PerspectiveCamera()
  const unbobbedProjection = new M4()
  const unbobbedProjectionInverse = new M4()
  const hand = new THREE.Group()
  hand.matrixAutoUpdate = false
  handScene.add(hand)
  const arm = buildFirstPersonArm(localSkinTexture || skin)
  arm.matrixAutoUpdate = false
  hand.add(arm)
  const itemRig = new THREE.Group()
  itemRig.matrixAutoUpdate = false
  hand.add(itemRig)
  const held = {}
  const addHeld = (key, obj, m) => {
    obj.matrixAutoUpdate = false
    obj.matrix.copy(m)
    const g = new THREE.Group()
    g.add(obj)
    g.visible = false
    itemRig.add(g)
    held[key] = g
  }
  const tool = (name) => new THREE.Mesh(extrudeSprite(img('items', name)), spriteMat)
  const spriteDisplay = display([1.13, 3.2, 1.13], [0, -90, 25], 0.68)
  const blockDisplay = display([0, 0, 0], [0, 45, 0], 0.4)
  const thinBlockDisplay = display([0, 4.2, 0], [0, 45, 0], 0.4)
  addHeld('stick', tool('stick'), spriteDisplay)
  const thirdPersonStick = held.stick.children[0].geometry.clone().applyMatrix4(new THREE.Matrix4().set(
    1.15, -0.15, 0, 0,
    -0.15, 1.15, 0, 0,
    0, 0, 1.25, 0,
    0, 0, 0, 1
  ))
  addHeld('bow-1', tool('bow_standby'), spriteDisplay)
  for (let i = 0; i < 3; i++) addHeld(`bow${i}`, tool(`bow_pulling_${i}`), spriteDisplay)
  addHeld('pearl', tool('ender_pearl'), spriteDisplay)
  const glintTime = { value: 0 }
  const withItemGlint = (material) => {
    material.onBeforeCompile = shader => {
      shader.uniforms.itemGlintTime = glintTime
      shader.vertexShader = 'varying vec3 itemGlintPosition;\n' + shader.vertexShader.replace(
        '#include <begin_vertex>',
        '#include <begin_vertex>\nitemGlintPosition = position;'
      )
      shader.fragmentShader = `uniform float itemGlintTime;
        varying vec3 itemGlintPosition;
        ${shader.fragmentShader.replace('#include <color_fragment>', `#include <color_fragment>
          vec3 p = itemGlintPosition;
          float band = fract(dot(p, vec3(1.35, 0.78, 1.06)) + itemGlintTime);
          float glint = smoothstep(0.28, 0.55, band) * (1.0 - smoothstep(0.55, 0.68, band));
          diffuseColor.rgb = mix(diffuseColor.rgb, vec3(0.58, 0.26, 0.94), glint * 0.24);
        `)}`
    }
    return material
  }
  const feather = tool('feather')
  feather.material = withItemGlint(spriteMat.clone())
  addHeld('feather', feather, spriteDisplay)
  const heldPlateGeo = new THREE.BoxGeometry(14 / 16, 1 / 16, 14 / 16)
  {
    const side = [1, 15, 15, 16]
    const flat = [1, 1, 15, 15]
    const rects = [side, side, flat, flat, side, side]
    const uv = heldPlateGeo.attributes.uv
    rects.forEach(([x0, y0, x1, y1], f) => {
      uv.setXY(f * 4, x0 / 16, 1 - y0 / 16)
      uv.setXY(f * 4 + 1, x1 / 16, 1 - y0 / 16)
      uv.setXY(f * 4 + 2, x0 / 16, 1 - y1 / 16)
      uv.setXY(f * 4 + 3, x1 / 16, 1 - y1 / 16)
    })
    const n = heldPlateGeo.attributes.normal
    const colors = []
    for (let i = 0; i < n.count; i++) {
      const shade = n.getY(i) > 0.5 ? 1 : n.getY(i) < -0.5 ? 0.5 : Math.abs(n.getZ(i)) > 0.5 ? 0.8 : 0.6
      const c = Math.pow(shade, 2.2)
      colors.push(c, c, c)
    }
    heldPlateGeo.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3))
    heldPlateGeo.translate(0, 0.5 / 16 - 0.5, 0)
  }
  const heldPlateMat = withItemGlint(new THREE.MeshBasicMaterial({ map: makeTexture('blocks', 'gold_block'), vertexColors: true }))
  addHeld('plate', new THREE.Mesh(heldPlateGeo, heldPlateMat), thinBlockDisplay)
  const cube = new THREE.Mesh(blockCubeGeometry(atlas, ID[C.PLACE_BLOCK]), chunkMat)
  addHeld('block', cube, blockDisplay)
  const editorCube = new THREE.Mesh(new THREE.BufferGeometry(), chunkMat)
  addHeld('editorBlock', editorCube, blockDisplay)
  let shownEditorBlock = 0
  const editorBlockId = (player) => {
    const block = player.creativeSlots?.[player.slot]
    return block ? block + (game.map?.base ?? 0) : 0
  }
  onLoadout(() => {
    hud.refreshHotbar()
    cube.geometry.dispose()
    cube.geometry = blockCubeGeometry(atlas, ID[C.PLACE_BLOCK])
    sendLoadout()
  })

  const armModel = chain(mt(-5 / 16, 2 / 16, 0), new M4().makeRotationZ(0.1), mrx(180), mt(-1 / 16, 2 / 16, 0), msc(2 / 1.8, 2 / 1.8, 2 / 1.8))
  const handState = { tick: 0, h: 1, oh: 1, shown: undefined, xb: 0, oxb: 0, yb: 0, oyb: 0, init: false }
  const viewBob = { distance: 0, previousDistance: 0, amount: 0, previousAmount: 0 }
  const bobTransform = (alpha) => {
    if (!settings.viewBobbing || !started || !local.alive || local.spectator || !worldLoading.hidden) return null
    const amount = lerp(viewBob.previousAmount, viewBob.amount, alpha)
    if (amount < 0.0001) return null
    const phase = -Math.PI * lerp(viewBob.previousDistance, viewBob.distance, alpha)
    const sway = Math.sin(phase) * amount
    return chain(
      mt(sway * 0.5, -Math.abs(Math.cos(phase)) * amount, 0),
      mrz(sway * 3),
      mrx(Math.abs(Math.cos(phase - 0.2)) * amount * 5)
    )
  }
  const wrapDeg = (a) => ((((a + 180) % 360) + 360) % 360) - 180
  const handKey = () => {
    if (!local.alive) return null
    if (local.creative) return editorBlockId(local) ? 'editorBlock' : 'empty'
    const def = game.map?.parkour ? null : C.HOTBAR[local.slot]
    if (!def) return 'empty'
    // Out of pearls: show an empty hand instead of a pearl.
    if (def.type === 'pearl' && (local.pearls ?? 0) <= 0) return 'empty'
    if (def.type === 'bow') {
      const bt = online ? visualBowTicks : local.bowTicks
      const f = bt / 20
      return 'bow' + (bt < 0 ? -1 : f >= 0.9 ? 2 : f > 0.65 ? 1 : 0)
    }
    return def.type
  }
  const remoteBlockGeometry = new Map()
  const syncHeldItem = (model, player) => {
    const replicated = online && player !== local
    const editorId = editorBlockId(player)
    const type = editorId ? 'block' : replicated ? player.heldItem : C.HOTBAR[player.slot]?.type
    const block = replicated ? player.heldBlock : C.PLACE_BLOCK
    let key = type || 'empty'
    if (editorId) key = 'editorBlock:' + editorId
    else if (player.creativeSlots != null || game.map?.parkour || (type === 'pearl' && player.pearls <= 0)) key = 'empty'
    else if (type === 'block') key = 'block:' + block
    else if (type === 'bow') {
      const ticks = player.bowTicks ?? -1
      key = 'bow' + (ticks < 0 ? -1 : ticks >= 18 ? 2 : ticks > 13 ? 1 : 0)
    }
    if (model.heldKey === key) return
    model.heldKey = key
    if (model.heldMesh) model.armR.remove(model.heldMesh)
    model.heldMesh = null
    if (key === 'empty') return

    let mesh
    if (type === 'block') {
      const id = editorId || ID[block]
      if (!id) return
      if (!remoteBlockGeometry.has(id)) remoteBlockGeometry.set(id, blockCubeGeometry(atlas, id))
      mesh = new THREE.Mesh(remoteBlockGeometry.get(id), chunkMat)
    } else {
      const source = held[key]?.children[0]
      if (!source) return
      mesh = new THREE.Mesh(type === 'stick' ? thirdPersonStick : source.geometry, source.material)
    }
    mesh.position.set(-model.scale, -9 * model.scale, 2.4 * model.scale)
    mesh.scale.setScalar(0.48)
    if (type === 'block') {
      mesh.scale.setScalar(0.36)
      mesh.position.z += 0.13
      mesh.rotation.y = Math.PI / 8
    } else if (type === 'plate') {
      mesh.position.y += 0.18
      mesh.position.z += 0.11
    } else if (type === 'pearl') {
      mesh.scale.setScalar(0.37)
      mesh.rotation.x = -Math.PI / 2
      mesh.position.z += 0.10
    } else {
      mesh.rotation.y = -Math.PI / 2
      if (type === 'bow') {
        mesh.rotation.z = Math.PI
        mesh.scale.setScalar(0.58)
        // Anchor the middle of the wooden limb to the hand in every bow frame.
        const grip = new THREE.Vector3(3.5 / 16 - 0.5, 0.5 - 8.5 / 16, 0)
        mesh.position.sub(grip.multiply(mesh.scale).applyQuaternion(mesh.quaternion))
      } else if (type === 'stick') {
        mesh.scale.setScalar(0.42)
        mesh.rotation.z = -Math.PI / 5
        mesh.position.z += 0.18
      }
    }
    model.armR.add(mesh)
    model.heldMesh = mesh
  }
  const handGroup = (k) => (k && k.startsWith('bow') ? 'bow' : k)
  const handTick = () => {
    const st = handState
    const next = handKey()
    const pitch = local.pitch / D2R
    const yaw = local.yaw / D2R
    if (!st.init) {
      st.init = true
      st.shown = next
      st.xb = pitch
      st.yb = yaw
    }
    st.oh = st.h
    st.oxb = st.xb
    st.oyb = st.yb
    if (handGroup(st.shown) === handGroup(next)) st.shown = next
    const target = st.shown === next ? 1 : 0
    st.h += Math.max(-0.4, Math.min(0.4, target - st.h))
    if (st.h < 0.1) st.shown = next
    st.xb += (pitch - st.xb) * 0.5
    st.yb += wrapDeg(yaw - st.yb) * 0.5
  }
  const updateHand = (alpha, bob) => {
    const editorId = editorBlockId(local)
    if (editorId && editorId !== shownEditorBlock) {
      editorCube.geometry.dispose()
      editorCube.geometry = blockCubeGeometry(atlas, editorId)
      shownEditorBlock = editorId
    }
    const st = handState
    while (st.tick < clientAnimationTick) {
      st.tick++
      handTick()
    }
    const shown = local.alive && !local.spectator && st.init ? st.shown : null
    for (const k in held) held[k].visible = k === shown
    arm.visible = shown === 'empty'
    itemRig.visible = shown !== null && shown !== 'empty'
    if (shown === null) return
    const pi = Math.PI
    const handK = Math.tan(camera.fov * D2R / 2) / Math.tan(70 * D2R / 2)
    const invH = 1 - lerp(st.oh, st.h, alpha)
    const m = msc(handK, handK, 1)
    if (bob) m.multiply(bob)
    m.multiply(mrx(((local.pitch / D2R) - lerp(st.oxb, st.xb, alpha)) * 0.1))
    m.multiply(mry(wrapDeg(local.yaw / D2R - lerp(st.oyb, st.yb, alpha)) * 0.1))
    const s = (clientAnimationTick + alpha - local.swingTick) / 6
    const a = s >= 0 && s < 1 ? s : 0
    const sq = Math.sqrt(a)
    // The arm uses its own first-person pose while the item has an additional
    // item-specific transform.  Build this pose for every live hand state;
    // previously it was only assigned for an empty slot, leaving a visible arm
    // at the camera origin whenever an item was selected.
    const armM = m.clone()
    armM.multiply(mt(-0.3 * Math.sin(sq * pi) + 0.64000005, 0.4 * Math.sin(sq * pi * 2) - 0.6 + invH * -0.6, -0.4 * Math.sin(a * pi) - 0.71999997))
    armM.multiply(mry(45)).multiply(mry(Math.sin(sq * pi) * 70)).multiply(mrz(Math.sin(a * a * pi) * -20))
    armM.multiply(mt(-1, 3.6, 3.5)).multiply(mrz(120)).multiply(mrx(200)).multiply(mry(-135)).multiply(mt(5.6, 0, 0))
    arm.matrix.copy(armM.multiply(armModel))
    arm.matrixWorldNeedsUpdate = true
    if (shown === 'empty') {
      itemRig.visible = false
      return
    }
    const bt = online ? visualBowTicks : local.bowTicks
    const im = m.clone()
    if (handGroup(shown) === 'bow' && bt >= 0) {
      const th = bt + alpha
      let p = th / 20
      p = Math.min(1, (p * p + p * 2) / 3)
      im.multiply(mt(0.56, -0.52 + invH * -0.6, -0.72))
      im.multiply(mt(-0.2785682, 0.18344387, 0.15731531)).multiply(mrx(-13.935)).multiply(mry(35.3)).multiply(mrz(-9.785))
      if (p > 0.1) im.multiply(mt(0, Math.sin((th - 0.1) * 1.3) * (p - 0.1) * 0.004, 0))
      im.multiply(mt(0, 0, p * 0.04)).multiply(msc(1, 1, 1 + p * 0.2)).multiply(mry(-45))
    } else {
      const g = Math.sin(sq * pi)
      im.multiply(mt(-0.4 * g, 0.2 * Math.sin(sq * pi * 2), -0.2 * Math.sin(a * pi)))
      im.multiply(mt(0.56, -0.52 + invH * -0.6, -0.72))
      im.multiply(mry(45 + Math.sin(a * a * pi) * -20)).multiply(mrz(g * -20)).multiply(mrx(g * -80)).multiply(mry(-45))
    }
    itemRig.matrix.copy(im)
    itemRig.matrixWorldNeedsUpdate = true
  }
  const gripFor = () => ({ t: [0, -0.7, 0], r: [0, 0, 0], s: 1, o: [0.37, 0.32, 0] })

  const outline = new THREE.LineSegments(
    new THREE.EdgesGeometry(new THREE.BoxGeometry(1.004, 1.004, 1.004)),
    new THREE.LineBasicMaterial({ color: 0x000000 })
  )
  outline.visible = false
  scene.add(outline)

  const menu = document.getElementById('menu')
  const pauseBlur = document.getElementById('pauseBlur')
  const pause = document.getElementById('pause')
  const options = document.getElementById('options')
  const controls = document.getElementById('controls')
  const stats = document.getElementById('stats')
  const chatSettings = document.getElementById('chatSettings')
  const btnResume = document.getElementById('btnResume')
  const btnBackToServerList = document.getElementById('btnBackToServerList')
  const btnStats = document.getElementById('btnStats')
  const btnStatsDone = document.getElementById('btnStatsDone')
  const btnStatsOnline = document.getElementById('btnStatsOnline')
  const btnStatsOffline = document.getElementById('btnStatsOffline')
  const btnStatsAll = document.getElementById('btnStatsAll')
  const btnStatsSort = document.getElementById('btnStatsSort')
  const statsList = document.getElementById('statsList')
  const btnOptions = document.getElementById('btnOptions')
  const btnOptionsDone = document.getElementById('btnOptionsDone')
  const btnControls = document.getElementById('btnControls')
  const btnControlsDone = document.getElementById('btnControlsDone')
  const btnResetSettings = document.getElementById('btnResetSettings')
  const btnToggleSprint = document.getElementById('btnToggleSprint')
  const btnViewBobbing = document.getElementById('btnViewBobbing')
  const btnFullBright = document.getElementById('btnFullBright')
  const btnGuiScale = document.getElementById('btnGuiScale')
  const sldSens = document.getElementById('sldSens')
  const sldFov = document.getElementById('sldFov')
  const sldVolume = document.getElementById('sldVolume')
  const btnChatSettingsOpen = document.getElementById('btnChatSettingsOpen')
  const btnChangeBlocks = document.getElementById('btnChangeBlocks')
  const btnBlockPickerDone = document.getElementById('btnBlockPickerDone')
  const btnHotbarOpen = document.getElementById('btnHotbarOpen')
  const btnHotbarSave = document.getElementById('btnHotbarSave')
  const btnHotbarReset = document.getElementById('btnHotbarReset')
  const btnHotbarCancel = document.getElementById('btnHotbarCancel')
  const blockPicker = document.getElementById('blockPicker')
  const btnKillMsgs = document.getElementById('btnKillMsgs')
  const btnKillMsgDone = document.getElementById('btnKillMsgDone')
  const killMsgPicker = document.getElementById('killMsgPicker')
  const hotbarEditor = document.getElementById('hotbarEditor')
  const btnChatSettingsDone = document.getElementById('btnChatSettingsDone')
  const btnChatTL = document.getElementById('btnChatTL')
  const btnChatTR = document.getElementById('btnChatTR')
  const btnChatBL = document.getElementById('btnChatBL')
  const btnChatBR = document.getElementById('btnChatBR')
  const sldChatLen = document.getElementById('sldChatLen')
  const sldChatOpacity = document.getElementById('sldChatOpacity')
  const sldChatTextOpacity = document.getElementById('sldChatTextOpacity')
  const controlsList = document.getElementById('controlsList')
  const chatWrap = document.getElementById('chatWrap')
  const chatLog = document.getElementById('chatLog')
  const chatInput = document.getElementById('chatInput')
  const mapVote = document.getElementById('mapVote')
  const mapVoteNotice = document.getElementById('mapVoteNotice')
  let activeMapVote = null
  let submittedMapVote = null
  const chatBox = document.getElementById('chatBox')
  const chatView = document.getElementById('chatView')
  const chatSuggestions = document.getElementById('chatSuggestions')

  // Render all static menu text with Minecraft's own bitmap font (the same
  // ascii.png glyph atlas the game already uses for the HUD) instead of a
  // browser font, so the menus read like the real game.
  document.querySelectorAll('.mc-title').forEach((el) => setPixelText(el, el.textContent.trim(), 3, '#ffffff'))
  document.querySelectorAll('.mc-btn:not(.coffee-link)').forEach((el) => setPixelText(el, el.textContent.trim(), 2, '#e0e0e0'))
  document.querySelectorAll('.mc-label').forEach((el) => setPixelText(el, el.textContent.trim(), 2, '#d8d8d8'))
  document.querySelectorAll('.mc-stats-col-name, .mc-stats-col').forEach((el) => setPixelText(el, el.textContent.trim(), 2, '#ffffa0'))
  let locked = false
  let invOpen = false
  let started = false
  let paused = false
  let chatOpen = false
  let suppressPause = false
  let lastCloseAt = 0
  let rebindAction = null
  let allPlayerStats = []
  let statsFilter = 'all'
  let leaderboardStatus = ''
  const STATS_SORT_FIELDS = [
    { key: 'kills', label: 'Kills' },
    { key: 'deaths', label: 'Deaths' },
    { key: 'maxKillStreak', label: 'Max Streak' },
    { key: 'deathStreak', label: 'Death Streak' },
    { key: 'pearlsThrown', label: 'Pearls Thrown' },
    { key: 'blocksPlaced', label: 'Blocks Placed' }
  ]
  let statsSortIndex = 0
  const keys = {}
  let lastW = 0
  let sprintToggled = false
  let swimToggled = false
  let lastWaterContact = -Infinity
  let sprintKeyHeld = false
  let sprintCombo = false
  let wheelAcc = 0
  // One-shot: tell the server the player toggled sprint OFF. The server keeps
  // its own sprint state and otherwise only clears it on releasing forward,
  // sneaking or a wall hit, so it would keep moving at sprint speed while the
  // client predicts walking and the drift got snapped back (~1 block).
  let sprintStopPending = false
  let socket = null
  let online = false
  let allowUnload = false
  let activeServer = null
  let joinedAccount = null
  let joinedAdmin = false
  let reconnectTimer
  let renewSessionTimer
  let pendingJoin = null
  const connectionStatus = document.getElementById('connectionStatus')
  const worldLoading = document.getElementById('worldLoading')
  const worldLoadingName = document.getElementById('worldLoadingName')
  const worldLoadingStatus = document.getElementById('worldLoadingStatus')
  const lavaFire = document.getElementById('lavaFire')
  const arenaLoadingImages = ['world-loading.webp', 'space-loading.webp', 'turtle-loading.webp']
  let arenaLoadingImage = Math.floor(Math.random() * arenaLoadingImages.length)
  let loadingImageTimer = null
  const setLoadingImage = (file) => worldLoading.style.setProperty('--terrain-image', `url(/maps/${file})`)
  const nextArenaLoadingImage = () => {
    setLoadingImage(arenaLoadingImages[arenaLoadingImage])
    arenaLoadingImage = (arenaLoadingImage + 1) % arenaLoadingImages.length
  }
  let loadingDestination = null
  let nextParkourSync = 0
  const beginWorldLoad = (server, name = null) => {
    if (loadingDestination !== server) {
      clearInterval(loadingImageTimer)
      if (server === 'parkour') setLoadingImage('parkour-loading.webp')
      else {
        nextArenaLoadingImage()
        loadingImageTimer = setInterval(nextArenaLoadingImage, 4000)
      }
    }
    loadingDestination = server
    worldLoading.hidden = false
    const title = name ?? (server === 'parkour' ? 'Parkour' : 'KBFFA')
    worldLoading.setAttribute('aria-label', `Loading ${title} terrain`)
    setPixelText(worldLoadingName, title, 3, '#9be1ff')
    setPixelText(worldLoadingStatus, 'Loading terrain...', 2, '#ffffff')
    parkour.reset()
    nextParkourSync = 0
  }
  const finishWorldLoad = () => {
    clearInterval(loadingImageTimer)
    loadingDestination = null
    worldLoading.hidden = true
  }
  const sendLoadout = () => {
    if (online && socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify({ type: 'loadout', hotbar: settings.hotbar.join(','), block: settings.placeBlock, killMsg: settings.killMsg }))
  }
  let selectedServer = null
  let clientAnimationTick = 0
  let visualBowTicks = -1
  let arenaEvent = null
  let announcedArenaEvent = null
  const networkBlocks = new Map()
  const blockPredictions = []
  const offlineEditorBlocks = new Map()
  const pendingInputs = []
  let lastInputAckAt = performance.now()
  let inputSeq = 0
  let placeSeq = 0
  let lastNetworkSnapshot = performance.now()
  let attackView = null
  let lastServerSnapshot = lastNetworkSnapshot
  let resumeToken = null
  let sessionSocket = null
  let resumeSnapshotAfter = null
  let clearPredictedBlocks = false
  let linkStarted = lastNetworkSnapshot
  const snapshotIsFresh = () => receivedMapSnapshot && resumeSnapshotAfter === null &&
    socket && socket === sessionSocket && socket.readyState === WebSocket.OPEN
    && performance.now() - lastServerSnapshot <= SNAPSHOT_STALL_MS
  let previousNetworkPlayers = new Map()

  const serverList = document.getElementById('serverList')
  const serverRows = document.createElement('div')
  serverRows.className = 'sl-inner'
  serverList.append(serverRows)
  const serverAd = document.createElement('div')
  serverAd.className = 'sl-ad'
  serverAd.hidden = true
  serverList.append(serverAd)
  mountServerListAd(serverAd)
  const playerName = document.getElementById('playerName')
  const playerNameBox = document.getElementById('playerNameBox')
  const playerNameView = document.getElementById('playerNameView')
  const joinServer = document.getElementById('joinServer')
  const refreshServers = document.getElementById('refreshServers')
  const statsButton = document.getElementById('statsButton')
  const joinErrorEl = document.getElementById('joinError')
  const lobbyStatsEl = document.getElementById('lobbyStats')
  const formatStats = (st) => st ? `Kills: ${st.kills}\nDeaths: ${st.deaths}\nCoins: ${st.coins ?? 0}\nMax kill streak: ${st.maxKillStreak}\nDeath streak: ${st.deathStreak}\nPearls thrown: ${st.pearlsThrown}\nBlocks placed: ${st.blocksPlaced}` : ''
  const mcText = (str, color = '#ffffff') => {
    const c = makeBitmapTextCanvas(str, 1, color, true)
    c.style.width = `calc(${c.width}px * var(--s))`
    c.style.height = `calc(${c.height}px * var(--s))`
    c.style.imageRendering = 'pixelated'
    c.style.display = 'block'
    return c
  }
  const mcSet = (el, str, color) => el.replaceChildren(mcText(str, color))
  const joinError = {
    set textContent(v) {
      joinErrorEl.replaceChildren()
      if (v) joinErrorEl.appendChild(mcText(v, '#ff5555'))
    }
  }

  let moderationNotice = sessionStorage.getItem('kbffaModerationNotice')
  sessionStorage.removeItem('kbffaModerationNotice')
  if (moderationNotice) joinError.textContent = moderationNotice
  let lobbyStatsTimer = 0
  const lobbyStats = {
    set textContent(v) {
      lobbyStatsEl.replaceChildren()
      clearTimeout(lobbyStatsTimer)
      if (!v) return lobbyStatsEl.classList.remove('show')
      for (const line of v.split('\n')) {
        const d = document.createElement('div')
        d.className = 'sl-line'
        d.appendChild(mcText(line))
        lobbyStatsEl.appendChild(d)
      }
      lobbyStatsEl.classList.add('show')
      lobbyStatsTimer = setTimeout(() => lobbyStatsEl.classList.remove('show'), 6000)
    }
  }
  mcSet(document.getElementById('slTitle'), 'Play Multiplayer')
  mcSet(joinServer, 'Join Server', '#e0e0e0')
  mcSet(statsButton, 'Statistics', '#e0e0e0')
  mcSet(refreshServers, 'Refresh', '#e0e0e0')
  const skinDialog = document.getElementById('skinDialog')
  const skinButton = document.getElementById('profilePic')
  const skinFile = document.getElementById('skinFile')
  const chooseSkin = document.getElementById('chooseSkin')
  const resetSkin = document.getElementById('resetSkin')
  const skinFilename = document.getElementById('skinFilename')
  const previewCanvas = document.getElementById('skinPreview')
  const skinStatus = document.getElementById('skinStatus')
  let skinPreview = null
  let inventoryPreview = null
  let inventoryPreviewUnavailable = false
  let previewUnavailable = false
  let currentSkinName = customSkin ? savedSkinName() || 'Custom skin' : 'Default skin'
  const showSkinFilename = () => {
    skinFilename.textContent = currentSkinName
    skinFilename.title = currentSkinName
  }
  const sendSkin = () => {
    if (online && socket?.readyState === WebSocket.OPEN) {
      socket.send(JSON.stringify({ type: 'set_skin', pixels: customSkin }))
    }
  }
  const applySkin = (pixels, filename = 'Default skin') => {
    saveSkin(pixels, filename)
    localSkinTexture?.dispose()
    customSkin = pixels
    localSkinTexture = skinTexture(pixels, skin.image)
    const texture = localSkinTexture || skin
    arm.children[0].material.map = texture
    arm.children[0].children[0].material.map = texture
    localModel.mat.map = localModel.overlay.map = texture
    skinPreview?.setTexture(texture)
    inventoryPreview?.setTexture(texture)
    currentSkinName = filename
    showSkinFilename()
    sendSkin()
    drawProfileHead()
  }
  mcSet(document.getElementById('skinHint'), 'Change skin', '#ffff55')
  skinButton.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); skinButton.click() }
  })
  skinButton.addEventListener('click', () => {
    showSkinFilename()
    skinDialog.showModal()
    if (!skinPreview && !previewUnavailable) {
      try {
        skinPreview = createSkinPreview(previewCanvas, localSkinTexture || skin)
      } catch {
        previewUnavailable = true
      }
    }
    skinStatus.textContent = previewUnavailable ? '3D preview unavailable.' : ''
  })
  chooseSkin.addEventListener('click', () => skinFile.click())
  skinFile.addEventListener('change', async () => {
    const file = skinFile.files[0]
    if (!file) return
    chooseSkin.disabled = resetSkin.disabled = true
    try {
      applySkin(await readSkin(file), file.name)
      skinStatus.textContent = previewUnavailable ? '3D preview unavailable.' : ''
    } catch (error) {
      skinStatus.textContent = error.message || 'Could not read that skin.'
    } finally {
      skinFile.value = ''
      chooseSkin.disabled = resetSkin.disabled = false
    }
  })
  resetSkin.addEventListener('click', () => {
    try {
      applySkin(null)
      skinStatus.textContent = previewUnavailable ? '3D preview unavailable.' : ''
    } catch {
      skinStatus.textContent = 'Could not update the saved skin.'
    }
  })
  let caretOn = true
  const renderName = () => {
    const v = playerName.value
    const focused = document.activeElement === playerName
    playerNameBox.classList.toggle('focus', focused)
    playerNameView.replaceChildren()
    if (v) playerNameView.appendChild(mcText(v, '#e0e0e0'))
    else playerNameView.appendChild(mcText('Player name', '#808080'))
    if (focused && caretOn) {
      const pos = playerName.selectionStart ?? v.length
      const caret = document.createElement('div')
      caret.className = 'sl-caret'
      caret.style.left = `calc(${textWidth(v.slice(0, pos))}px * var(--s))`
      if (pos >= v.length) {
        caret.style.width = `calc(5px * var(--s))`
        caret.style.height = `calc(1px * var(--s))`
        caret.style.top = `calc(8px * var(--s))`
      }
      playerNameView.appendChild(caret)
    }
  }
  try { playerName.value = localStorage.getItem('kbffa_name') || '' } catch {}
  const slProfile = document.getElementById('slProfile')
  const profilePic = document.getElementById('profilePic')
  const profileName = document.getElementById('profileName')
  const nameHint = document.getElementById('nameHint')
  let nameLocked = true
  const signOutConfirm = document.getElementById('signOutConfirm')
  const renameScreen = document.getElementById('renameScreen')
  const renameInput = document.getElementById('renameInput')
  const renameError = document.getElementById('renameError')
  mcSet(document.getElementById('signOutTitle'), 'Are you sure you want to sign out?')
  mcSet(document.getElementById('signOutYes'), 'Sign out', '#e0e0e0')
  mcSet(document.getElementById('signOutNo'), 'Cancel', '#e0e0e0')
  mcSet(document.getElementById('renameTitle'), 'Change Name')
  mcSet(document.getElementById('renameDone'), 'Done', '#e0e0e0')
  mcSet(document.getElementById('renameCancel'), 'Cancel', '#e0e0e0')
  mcSet(nameHint, '', '#ffff55')
  const drawProfileHead = () => {
    const g = profilePic.getContext('2d')
    g.imageSmoothingEnabled = false
    g.clearRect(0, 0, 8, 8)
    let source = skin.image
    if (customSkin && customSkin.length === 21848) {
      try {
        const bytes = Uint8Array.from(atob(customSkin), ch => ch.charCodeAt(0))
        const full = document.createElement('canvas')
        full.width = full.height = 64
        full.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(bytes.buffer), 64, 64), 0, 0)
        source = full
      } catch {}
    }
    if (!source) return
    g.drawImage(source, 8, 8, 8, 8, 0, 0, 8, 8)
    g.drawImage(source, 40, 8, 8, 8, 0, 0, 8, 8)
  }
  drawProfileHead()
  let signedIn = false
  let profile = null
  let nameTimer = 0
  const showRenameError = (text) => renameError.replaceChildren(...(text ? [mcText(text, '#ff5555')] : []))
  const updateChangeName = () => {
    clearTimeout(nameTimer)
    const wait = profile ? profile.nextChange - Date.now() : 0
    nameLocked = !profile || wait > 0
    profileName.classList.toggle('locked', nameLocked)
    if (wait > 0) {
      const h = Math.floor(wait / 3600000), mn = Math.ceil((wait % 3600000) / 60000)
      mcSet(nameHint, `Change name in ${h}h ${mn}m`, '#ff5555')
      nameTimer = setTimeout(updateChangeName, Math.min(wait + 50, 60000))
    } else mcSet(nameHint, nameLocked ? '' : 'Change name', '#ffff55')
  }
  const applyProfile = (p) => {
    profile = { name: p.name, nextChange: p.nextChange ? Date.now() + (p.nextChange - (p.now ?? Date.now())) : 0 }
    if (p.name) {
      playerName.value = p.name
      playerName.readOnly = true
      mcSet(profileName, p.name, '#ffffff')
    } else {
      playerName.readOnly = false
      mcSet(profileName, 'Choose a name', '#a0a0a0')
    }
    playerNameBox.style.display = p.name ? 'none' : ''
    renderName()
    updateChangeName()
    drawProfileHead()
  }
  const requestProfile = () => { if (signedIn && socket?.readyState === WebSocket.OPEN) sendAccountMessage(socket, { type: 'profile' }) }
  const accountToken = setupAccount((el, text) => mcSet(el, text, '#e0e0e0'), message => { joinError.textContent = message }, user => {
    signedIn = Boolean(user)
    document.getElementById('namePart').hidden = !user
    drawProfileHead()
    if (user) {
      if (!profile) mcSet(profileName, user.displayName || 'Signed in with Google', '#ffffff')
      requestProfile()
    } else {
      profile = null
      playerName.readOnly = false
      playerNameBox.style.display = ''
      renderName()
    }
  }, () => new Promise(resolve => {
    signOutConfirm.classList.add('show')
    const done = (v) => () => { signOutConfirm.classList.remove('show'); resolve(v) }
    document.getElementById('signOutYes').onclick = done(true)
    document.getElementById('signOutNo').onclick = done(false)
  }))
  const closeRename = () => { renameScreen.classList.remove('show'); showRenameError('') }
  const openRename = () => {
    if (nameLocked) return
    renameInput.value = profile?.name || playerName.value
    showRenameError('')
    renameScreen.classList.add('show')
    renameInput.focus()
    renameInput.select()
  }
  profileName.addEventListener('click', openRename)
  profileName.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); openRename() }
  })
  const submitRename = () => {
    const n = renameInput.value.trim()
    if (!/^[A-Za-z][A-Za-z0-9_]{0,15}$/.test(n)) return showRenameError('Letters, numbers or _ only')
    if (profile?.name === n) return closeRename()
    sendAccountMessage(socket, { type: 'rename', name: n })
  }
  document.getElementById('renameDone').addEventListener('click', submitRename)
  document.getElementById('renameCancel').addEventListener('click', closeRename)
  renameInput.addEventListener('keydown', (e) => {
    e.stopPropagation()
    if (e.key === 'Enter') submitRename()
    if (e.key === 'Escape') closeRename()
  })
  let guestStatsToken
  const guestToken = () => {
    if (guestStatsToken) return guestStatsToken
    try { guestStatsToken = localStorage.getItem('kbffa_guest_stats') } catch {}
    if (!/^[a-f0-9]{32}$/.test(guestStatsToken ?? '')) {
      guestStatsToken = Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, '0')).join('')
      try { localStorage.setItem('kbffa_guest_stats', guestStatsToken) } catch {}
    }
    return guestStatsToken
  }
  let joinedAlias = ''
  const sendAccountMessage = async (ws, message, forceTokenRefresh = false) => {
    try {
      const { uid, idToken } = await accountToken(forceTokenRefresh)
      if (activeServer && uid !== joinedAccount) {
        connectionStatus.hidden = false
        connectionStatus.textContent = 'Your sign-in changed. Return to the server list to join again.'
        return
      }
      if (ws === socket && ws?.readyState === WebSocket.OPEN) {
        if (message.type === 'join') joinedAlias = message.name
        const personalStats = message.type === 'list' && message.personal
        const guestStats = !uid && (message.type === 'join' || personalStats) ? guestToken() : undefined
        ws.send(JSON.stringify({ ...message, idToken, guestStats }))
      }
    } catch (error) {
      if (ws !== socket) return
      if (pendingJoin === message) { pendingJoin = null; finishWorldLoad() }
      if (!forceTokenRefresh) joinError.textContent = error.message
    }
  }
  for (const ev of ['input', 'keyup', 'click', 'focus', 'blur', 'select']) playerName.addEventListener(ev, () => { caretOn = true; renderName() })
  playerName.addEventListener('input', () => { try { localStorage.setItem('kbffa_name', playerName.value) } catch {} })
  setInterval(() => { if (document.activeElement === playerName) { caretOn = !caretOn; renderName() } }, 500)
  renderName()
  let lastEntryClick = 0
  const selectEntry = (id) => {
    selectedServer = id
    serverList.focus({ preventScroll: true })
    for (const row of serverList.querySelectorAll('.sl-entry')) row.classList.toggle('selected', row.dataset.id === id)
    joinServer.disabled = !selectedServer
  }
  const joinSelected = () => {
    if (!selectedServer || pendingJoin) return
    moderationNotice = null
    pendingJoin = { type: 'join', server: selectedServer, name: playerName.value.trim() }
    beginWorldLoad(pendingJoin.server)
    joinError.textContent = 'Joining server...'
    if (pendingJoin.server === 'parkour') ensureParkourMap()
    if (socket?.readyState === WebSocket.OPEN) sendAccountMessage(socket, pendingJoin)
  }
  const drawServers = (servers) => {
    const rows = []
    if (selectedServer && !servers.some((s) => s.id === selectedServer)) selectedServer = null
    for (const server of servers) {
      const row = document.createElement('div')
      row.className = 'sl-entry' + (selectedServer === server.id ? ' selected' : '')
      row.dataset.id = server.id
      const icon = document.createElement('div')
      const isParkour = server.id === 'parkour'
      icon.className = 'sl-icon'
      icon.style.backgroundImage = isParkour ? 'url(/maps/parkour-icon.png)' : 'url(/maps/kbffa-icon.png)'
      icon.innerHTML = '<div class="sl-join"></div><div class="sl-hot"></div>'
      const name = document.createElement('div')
      name.className = 'sl-name'
      mcSet(name, server.name, '#ffffff')
      const motd1 = document.createElement('div')
      motd1.className = 'sl-motd'
      motd1.style.top = 'calc(14px * var(--s))'
      mcSet(motd1, isParkour ? 'Parkour' : 'Knockback FFA', '#808080')
      const motd2 = document.createElement('div')
      motd2.className = 'sl-motd'
      motd2.style.top = 'calc(23px * var(--s))'
      mcSet(motd2, isParkour ? 'Jump through Parkour Paradise' : 'Knock everyone into the void', '#808080')
      const status = document.createElement('div')
      status.className = 'sl-status'
      status.style.right = 'calc(22px * var(--s))'
      mcSet(status, `${server.players} player${server.players === 1 ? '' : 's'}`, '#808080')
      const ping = document.createElement('div')
      ping.className = 'sl-ping'
      ping.style.backgroundImage = 'url(/textures/gui/server_list/ping_5.png)'
      row.append(icon, name, motd1, motd2, status, ping)
      row.addEventListener(touchDevice ? 'click' : 'mousedown', (e) => {
        if (!touchDevice && e.button !== 0) return
        const r = icon.getBoundingClientRect()
        const overJoin = e.clientX >= r.left + r.width / 2 && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom
        const now = performance.now()
        const double = selectedServer === server.id && now - lastEntryClick < 250
        lastEntryClick = now
        selectEntry(server.id)
        if (overJoin || double) joinSelected()
      })
      rows.push(row)
    }
    serverRows.replaceChildren(...rows)
    joinServer.disabled = !selectedServer
    layoutList()
  }
  addEventListener('keydown', (e) => {
    if (menu.style.display === 'none' || started || skinDialog.open || stats.classList.contains('show')) return
    if (e.target.closest?.('button, a, input')) return
    if (e.code === 'Enter' || e.code === 'NumpadEnter') return joinSelected()
    if (e.code !== 'ArrowUp' && e.code !== 'ArrowDown') return
    const rows = [...serverList.querySelectorAll('.sl-entry')]
    if (!rows.length) return
    const at = rows.findIndex((r) => r.dataset.id === selectedServer)
    const next = e.code === 'ArrowDown' ? Math.min(rows.length - 1, at + 1) : Math.max(0, at < 0 ? 0 : at - 1)
    selectEntry(rows[next].dataset.id)
    rows[next].scrollIntoView({ block: "nearest" })
    e.preventDefault()
  })
  joinServer.disabled = true
  const slSb = document.getElementById('slScroll')
  const slThumb = slSb.querySelector('.sl-sb-thumb')
  const guiS = () => parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--s')) || 1
  const thumbH = (h, content) => Math.min(h - 8, Math.max(32, Math.floor(h * h / content)))
  const layoutList = () => {
    const s = guiS()
    serverList.style.setProperty('--sl-bx', `${-(Math.ceil(innerWidth / s) % 32) * s}px`)
    serverList.style.setProperty('--sl-by', `${-((Math.ceil(innerHeight / s) - 60) % 32) * s}px`)
    const h = serverList.clientHeight / s
    const content = serverList.scrollHeight / s
    const max = Math.round(content - h)
    slSb.classList.toggle('show', max > 0)
    if (max <= 0) return
    const bar = thumbH(h, content)
    const y = Math.max(0, Math.floor(Math.floor(serverList.scrollTop / s) * (h - bar) / max))
    slThumb.style.height = `calc(${bar}px * var(--s))`
    slThumb.style.top = `calc(${y}px * var(--s))`
  }
  serverList.addEventListener('scroll', layoutList)
  new ResizeObserver(layoutList).observe(serverList)
  serverList.addEventListener('wheel', (e) => {
    e.preventDefault()
    serverList.scrollTop += Math.sign(e.deltaY) * 18 * guiS()
  }, { passive: false })
  let sbDragY = null
  slSb.addEventListener('mousedown', (e) => {
    if (e.button !== 0) return
    e.preventDefault()
    e.stopPropagation()
    sbDragY = e.clientY
    slSb.classList.add('drag')
  })
  addEventListener('mousemove', (e) => {
    if (sbDragY === null) return
    const s = guiS()
    const r = serverList.getBoundingClientRect()
    const max = serverList.scrollHeight - serverList.clientHeight
    if (e.clientY < r.top) serverList.scrollTop = 0
    else if (e.clientY > r.bottom) serverList.scrollTop = max
    else {
      const h = serverList.clientHeight / s
      const bar = thumbH(h, serverList.scrollHeight / s)
      serverList.scrollTop += (e.clientY - sbDragY) * Math.max(1, (max / s) / (h - bar))
    }
    sbDragY = e.clientY
  })
  addEventListener('mouseup', () => { sbDragY = null; slSb.classList.remove('drag') })
  const camOffset = { x: 0, y: 0, z: 0 }
  const addCamOffset = (from, to) => {
    const dx = from.x - to.x
    const dy = from.y - to.y
    const dz = from.z - to.z
    if (Math.hypot(dx, dy, dz) > 3) {
      camOffset.x = camOffset.y = camOffset.z = 0
      return
    }
    camOffset.x += dx
    camOffset.y += dy
    camOffset.z += dz
  }
  const predictPlace = (h) => {
    local.useDelay = 4
    const x = h.x + h.nx
    const y = h.y + h.ny
    const z = h.z + h.nz
    if (!game.canPlace(x, y, z) || game.inSpawnBuildZone(x, y, z)) return
    for (const q of game.players.values()) {
      if (!q.alive) continue
      const b = playerBox(q.pos)
      if (b.minX - 0.12 < x + 1 && b.maxX + 0.12 > x && b.minY < y + 1 && b.maxY > y && b.minZ - 0.12 < z + 1 && b.maxZ + 0.12 > z) return
    }
    const material = /wool|leaves|snow|mud|grass/.test(C.PLACE_BLOCK) ? 'grass' : 'stone'
    playSound(material + '_place', { volume: 0.5 })
    placeSeq++
    blockPredictions.push({ seq: placeSeq, key: `${x},${y},${z}`, at: performance.now() })
    world.set(x, y, z, ID[C.PLACE_BLOCK])
    local.swingTick = clientAnimationTick
  }
  const applyFlightToggle = (requested) => {
    if (local.creative && requested) {
      local.flying = !local.flying
      local.vel.y = 0
    }
  }
  const reconcileLocal = (s, wasAlive) => {
    if (!Number.isInteger(s.inputAck)) {
      pendingInputs.length = 0
      const gap = Math.hypot(local.pos.x - s.pos.x, local.pos.y - s.pos.y, local.pos.z - s.pos.z)
      if (local.alive && wasAlive && gap < 0.6) return
      if (wasAlive && local.alive) addCamOffset(local.pos, s.pos)
      Object.assign(local.pos, s.pos)
      Object.assign(local.prev, s.pos)
      Object.assign(local.vel, s.vel)
      return
    }
    if (pendingInputs.length && pendingInputs[0].seq <= s.inputAck) {
      lastInputAckAt = performance.now()
      while (pendingInputs.length && pendingInputs[0].seq <= s.inputAck) pendingInputs.shift()
    }
    const sim = s.sim || {}
    const wasFlying = local.flying
    const spectatorSpeed = local.spectatorSpeed
    const currentPitch = local.pitch
    local.flying = !!sim.flying
    if (!local.alive) {
      pendingInputs.length = 0
      return
    }
    if (!wasAlive) {
      pendingInputs.length = 0
      local.fallDistance = 0
      Object.assign(local.pos, s.pos)
      Object.assign(local.prev, s.pos)
      Object.assign(local.vel, s.vel)
      local.onGround = s.onGround
      local.wantSprint = !!sim.ws
      local.jumpTicks = sim.jt || 0
      local.hCollide = !!sim.hc
    local.effects = (sim.eff || []).map((e) => [e[0], e[1], e[2]])
      return
    }
    if (local.horse) {
      Object.assign(local.pos, s.pos)
      Object.assign(local.prev, s.pos)
      Object.assign(local.vel, s.vel)
      local.onGround = s.onGround
      local.wantSprint = !!sim.ws
      local.jumpTicks = sim.jt || 0
      local.hCollide = !!sim.hc
      camOffset.x = camOffset.y = camOffset.z = 0
      return
    }
    const cur = {
      pos: { ...local.pos },
      prev: { ...local.prev },
      vel: { ...local.vel },
      onGround: local.onGround,
      wantSprint: local.wantSprint,
      sprinting: local.sprinting,
      sneaking: local.sneaking,
      jumpTicks: local.jumpTicks,
      hCollide: local.hCollide,
      stepDistance: local.stepDistance,
      yaw: local.yaw,
      input: { ...local.input },
      tap: local.act.sprintTap
    }
    Object.assign(local.pos, s.pos)
    Object.assign(local.vel, s.vel)
    local.onGround = s.onGround
    local.wantSprint = !!sim.ws
    local.jumpTicks = sim.jt || 0
    local.hCollide = !!sim.hc
    local.effects = (sim.eff || []).map((e) => [e[0], e[1], e[2]])
    const eventCount = game.events.length
    for (const r of pendingInputs) {
      Object.assign(local.prev, local.pos)
      local.input.fwd = r.fwd
      local.input.strafe = r.strafe
      local.input.jump = r.jump
      local.input.sneak = r.sneak
      local.input.swim = r.swim
      local.yaw = r.yaw
      local.pitch = r.pitch
      local.spectatorSpeed = r.spectatorSpeed
      if (r.stopSprint) local.wantSprint = false
      local.act.sprintTap = !!r.sprint
      applyFlightToggle(r.toggleFlight)
      game.move(local, false, r.drawingBow)
    }
    game.events.length = eventCount
    local.yaw = cur.yaw
    local.pitch = currentPitch
    local.spectatorSpeed = spectatorSpeed
    Object.assign(local.input, cur.input)
    local.act.sprintTap = cur.tap
    local.stepDistance = cur.stepDistance
    const error = Math.hypot(local.pos.x - cur.pos.x, local.pos.y - cur.pos.y, local.pos.z - cur.pos.z)
    if (error < 0.03 && wasFlying === local.flying) {
      Object.assign(local.pos, cur.pos)
      Object.assign(local.prev, cur.prev)
      Object.assign(local.vel, cur.vel)
      local.onGround = cur.onGround
      local.wantSprint = cur.wantSprint
      local.sprinting = cur.sprinting
      local.sneaking = cur.sneaking
      local.jumpTicks = cur.jumpTicks
      local.hCollide = cur.hCollide
      return
    }
    addCamOffset(cur.pos, local.pos)
    if (error > 3) Object.assign(local.prev, local.pos)
    else {
      local.prev.x = cur.prev.x + local.pos.x - cur.pos.x
      local.prev.y = cur.prev.y + local.pos.y - cur.pos.y
      local.prev.z = cur.prev.z + local.pos.z - cur.pos.z
    }
  }
  let receivedMapSnapshot = false
  let parkourMap = null
  let parkourAtlas = null
  let parkourLoading = null
  let parkourRetryAt = 0
  let arenaAssetVersion = null
  let serverArenaVersion = null
  let arenaLoading = null
  let arenaRetryAt = 0
  let parkourAim = null
  let parkourUseTarget = null
  const ensureParkourMap = () => {
    if (parkourMap || parkourLoading || performance.now() < parkourRetryAt) return
    parkourLoading = loadParkour().then(async (m) => {
      await loadBlockTextures([...m.textures, 'parkour_gateway', 'parkour_end_gateway'])
      parkourAtlas = buildAtlas()
      parkourAtlas.texture.anisotropy = Math.min(2, renderer.capabilities.getMaxAnisotropy())
      parkourMap = m
    }).catch(error => {
      console.error(error)
      parkourRetryAt = performance.now() + 2000
    }).finally(() => { parkourLoading = null })
  }
  const useWorldAtlas = (wantParkour) => {
    const nextAtlas = wantParkour ? parkourAtlas : arenaAtlas
    if (atlas === nextAtlas) return
    atlas = nextAtlas
    renderer.setPixelRatio(wantParkour ? Math.min(devicePixelRatio, 1) : arenaPixelRatio)
    chunkMat.map = waterMat.map = atlas.texture
    chunkMat.needsUpdate = waterMat.needsUpdate = true
    shownEditorBlock = 0
    for (const geometry of remoteBlockGeometry.values()) geometry.dispose()
    remoteBlockGeometry.clear()
    for (const model of [localModel, ...models.values()]) model.heldKey = null
    cube.geometry.dispose()
    cube.geometry = blockCubeGeometry(atlas, ID[C.PLACE_BLOCK])
  }
  const ensureArenaAssets = () => {
    if (arenaLoading || performance.now() < arenaRetryAt || arenaAssetVersion === serverArenaVersion) return
    const version = serverArenaVersion
    arenaLoading = loadArenas(version).then(freshArenas => {
      arenas = freshArenas
      arenaAssetVersion = version
    }).catch(error => {
      console.error(error)
      arenaRetryAt = performance.now() + 2000
    }).finally(() => { arenaLoading = null })
  }
  const syncSnapshot = (snapshot) => {
    const player = snapshot.players.find(s => s.id === local.id)
    if (!player) return
    const wantParkour = !!player.parkour
    const destination = wantParkour ? 'parkour' : 'kbffa'
    if (loadingDestination && loadingDestination !== destination) return
    if (activeServer !== destination) beginWorldLoad(destination)
    activeMapVote = snapshot.mapVote ?? null
    arenaEvent = wantParkour ? null : snapshot.arenaEvent
    updateMapVote()
    activeServer = destination
    if (wantParkour) parkour.receive(snapshot.events, local.id)
    if (wantParkour && !parkourMap) {
      receivedMapSnapshot = false
      ensureParkourMap()
      connectionStatus.hidden = false
      connectionStatus.textContent = 'Loading Parkour...'
      return
    }
    if (!wantParkour && arenaAssetVersion !== serverArenaVersion) {
      receivedMapSnapshot = false
      ensureArenaAssets()
      connectionStatus.hidden = false
      connectionStatus.textContent = 'Loading arena...'
      return
    }
    const mapKey = wantParkour ? 'parkour' : snapshot.mapRevision
    const changedMap = !receivedMapSnapshot || mapKey !== game.mapKey
    const switchedWorld = wantParkour !== (game.mapKey === 'parkour')
    if (switchedWorld) hud.mapTitle.replaceChildren()

    const previousSeconds = game.mapSeconds
    game.mapSeconds = snapshot.mapSeconds
    game.mapRevision = snapshot.mapRevision
    if (!changedMap) {
      for (const [key, block] of offlineEditorBlocks) {
        const [x, y, z] = key.split(',').map(Number)
        world.set(x, y, z, block)
      }
    }
    offlineEditorBlocks.clear()
    if (changedMap) {
      parkourAim = parkourUseTarget = null
      local.fallDistance = 0
      game.mapKey = mapKey
      if (!wantParkour) parkour.reset()
      else parkour.terrainOriginal.clear()
      swimToggled = false
      lastWaterContact = -Infinity
      game.map = wantParkour ? parkourMap : arenas[snapshot.mapRevision % arenas.length]
      pause.classList.toggle('parkour-menu', wantParkour)
      world.onSet = null
      clearChunks()
      regionShift = wantParkour ? 1 : 2
      useWorldAtlas(wantParkour)
      world.reset(wantParkour ? parkourMap.dims : C.WORLD)
      game.map.build(world)
      game.updateSpawnPlatform()
      bountyPosters.setMap(game.map, wantParkour)
      new SkyLight(world)
      networkBlocks.clear()
      previousNetworkPlayers.clear()
      blockPredictions.length = pendingInputs.length = 0
      camOffset.x = camOffset.y = camOffset.z = 0
    }
    if (changedMap && !wantParkour) {
      if (receivedMapSnapshot && !switchedWorld) {
        playSound('chicken_egg')
      }
      if (loadingDestination !== 'kbffa') hud.showMapTitle('Jump Down', game.map.name, 3000, '#ffcc55')
    } else if (!wantParkour && game.mapSeconds >= 1 && game.mapSeconds <= 5 &&
               (!receivedMapSnapshot || game.mapSeconds !== previousSeconds)) {
      hud.showMapTitle(String(game.mapSeconds), 'Map Changing', 1200)
      playSound('countdown_tick')
    }
    if (arenaEvent && worldLoading.hidden) {
      const eventKey = `${snapshot.mapRevision}:${arenaEvent.kind}`
      if (announcedArenaEvent !== eventKey) {
        announcedArenaEvent = eventKey
        hud.showMapTitle(arenaEvent.title, ARENA_EVENT_SUBTITLES[arenaEvent.kind] ?? '', 4500, '#ffaa00')
      }
    }
    receivedMapSnapshot = true
    const receivedAt = performance.now()
    const seen = new Set()
    const oldPlayers = previousNetworkPlayers
    previousNetworkPlayers = new Map(snapshot.players.map((state) => [state.id, state]))
    let localSync = null
    for (const state of snapshot.players) {
      if (state.id !== local.id && !!state.parkour !== wantParkour) continue
      let p = game.players.get(state.id)
      if (!p && state.id === local.id) p = local
      if (!p) {
        p = game.addPlayer(state.name, false, state.id)
      }
      seen.add(p.id)
      p.name = state.name
      p.displayName = state.displayName
      const spectator = !!state.sim?.spectator
      const modeChanged = p.spectator !== spectator || p.creative !== Array.isArray(state.creativeSlots)
      p.spectator = spectator
      p.burning = !!state.sim?.burning
      const prior = oldPlayers.get(state.id)
      if (p !== local) {
        Object.assign(p.pos, state.pos)
        Object.assign(p.prev, prior?.pos || state.pos)
        Object.assign(p.vel, state.vel)
      }
      if (p === local) {
        const movedByServer = prior?.movementEpoch != null && prior.movementEpoch !== state.movementEpoch
        const wasAlive = p.alive && !changedMap && !movedByServer
        if (modeChanged) {
          p.spectatorSpeed = 4
          lastCreativeJump = -Infinity
          flightToggleQueued = false
          pendingInputs.length = 0
        }
        if (Number.isFinite(state.ping)) p.ping = state.ping
        const { pos, prev, vel, yaw, pitch, prevYaw, prevPitch, input, act, swingTick, onGround, sneaking, sprinting, slot, sim, ping, ...serverState } = state
        Object.assign(p, serverState)
        p.creative = Array.isArray(state.creativeSlots)
        localSync = { state, wasAlive: wasAlive && !modeChanged }
      } else Object.assign(p, state)
    }
    for (const [id, p] of game.players) if (p !== local && !seen.has(id)) game.removePlayer(id)
    game.time = snapshot.time
    lastNetworkSnapshot = receivedAt
    const nextBlocks = new Map((wantParkour ? [] : snapshot.blocks)?.map((b) => [`${b.x},${b.y},${b.z}`, b]) || [])
    const resolved = []
    if (localSync) {
      const ack = localSync.state.placeAck
      const legacy = !Number.isInteger(ack)
      while (blockPredictions.length && (clearPredictedBlocks || (legacy ? receivedAt - blockPredictions[0].at > 400 : blockPredictions[0].seq <= ack))) resolved.push(blockPredictions.shift().key)
      clearPredictedBlocks = false
    }
    const pending = new Set(blockPredictions.map((b) => b.key))
    for (const [key, block] of networkBlocks) {
      if (!nextBlocks.has(key) && !pending.has(key)) game.world.set(block.x, block.y, block.z, 0)
    }
    for (const [key, block] of nextBlocks) {
      if (pending.has(key)) continue
      if (!networkBlocks.has(key) || networkBlocks.get(key).id !== block.id) game.world.set(block.x, block.y, block.z, block.id)
    }
    for (const key of resolved) {
      if (pending.has(key)) continue
      const [x, y, z] = key.split(',').map(Number)
      game.world.set(x, y, z, nextBlocks.get(key)?.id ?? 0)
    }
    networkBlocks.clear()
    for (const [key, block] of nextBlocks) networkBlocks.set(key, block)
    // Apply collision changes before replaying the unacknowledged movement.
    if (wantParkour) parkour.applyTerrain(world, game.map.base, player.pos, snapshot.parkourBlocks)
    if (localSync) {
      const respawned = snapshot.events?.some(event => event.type === 'respawn' && event.id === local.id)
      if (respawned) swimToggled = false
      const parkourTeleport = wantParkour && snapshot.events?.findLast(event => event.type === 'pk_tp' && event.to === local.id)
      const teleported = respawned || parkourTeleport ||
        snapshot.events?.some(event => event.type === 'teleport' && event.id === local.id)
      if (teleported) {
        pendingInputs.length = 0
        camOffset.x = camOffset.y = camOffset.z = 0
      }
      if (parkourTeleport && parkourTeleport.extra.rotate !== false) {
        local.yaw = local.prevYaw = parkourTeleport.extra.yaw
        local.pitch = local.prevPitch = parkourTeleport.extra.pitch
      }
      reconcileLocal(localSync.state, localSync.wasAlive && !teleported)
    }
    const syncEntities = (target, states = []) => {
      const existing = new Map(target.map((entity) => [entity.id, entity]))
      target.length = 0
      for (const state of states) {
        const entity = existing.get(state.id) || {}
        Object.assign(entity, state)
        target.push(entity)
      }
    }
    syncEntities(game.plates, snapshot.plates)
    syncEntities(game.arrows, snapshot.arrows)
    syncEntities(game.pearls, snapshot.pearls)
    for (const ev of snapshot.events || []) {
      // Local footsteps come from movement prediction.
      if (ev.id === local.id && (ev.type === 'step' || ev.type === 'fall_small' || ev.type === 'fall_big')) continue
      game.events.push(ev)
    }
    if (snapshot.stats) local.stats = snapshot.stats
    if (blockPicker.classList.contains('show')) refreshChestSel()
    if (killMsgPicker.classList.contains('show')) refreshKillMsgs()
  }
  const renewSession = (ws) => {
    if (socket !== ws || ws.readyState !== WebSocket.OPEN || !joinedAccount) return
    sendAccountMessage(ws, { type: 'renew_session' }, true)
    renewSessionTimer = setTimeout(() => renewSession(ws), 15000)
  }
  const scheduleSessionRenewal = (ws, expiresAt) => {
    clearTimeout(renewSessionTimer)
    if (!joinedAccount) return
    const delay = Number.isFinite(expiresAt) ? Math.max(1000, expiresAt - Date.now() - 240000) : 15000
    renewSessionTimer = setTimeout(() => renewSession(ws), delay)
  }
  const openInflate = (ws, receive) => {
    const stream = new DecompressionStream('gzip')
    const reader = stream.readable.pipeThrough(new TextDecoderStream()).getReader()
    const read = async () => {
      let buffer = ''
      for (;;) {
        const { value, done } = await reader.read()
        if (done) return
        const lines = (buffer + value).split('\n')
        buffer = lines.pop()
        for (const line of lines) {
          try { receive(line) } catch (error) { console.error(error) }
        }
      }
    }
    read().catch(() => { if (socket === ws) reconnect() })
    return stream.writable.getWriter()
  }
  const connect = () => {
    const protocol = location.protocol === 'https:' ? 'wss:' : 'ws:'
    const ws = new WebSocket(`${protocol}//${location.host}/ws${window.DecompressionStream ? '?z=2' : ''}`)
    ws.binaryType = 'arraybuffer'
    let inflate
    let resumeThrough = 0
    socket = ws
    linkStarted = performance.now()
    if (!resumeToken) lastServerSnapshot = linkStarted
    const openTimer = setTimeout(() => {
      if (socket === ws && ws.readyState === WebSocket.CONNECTING) reconnect()
    }, RECONNECT_TIMEOUT_MS)
    ws.addEventListener('open', () => {
      clearTimeout(openTimer)
      if (socket !== ws) return
      if (activeServer && resumeToken) {
        resumeThrough = inputSeq
        const state = previousNetworkPlayers.get(local.id)
        const inputs = pendingInputs.slice(-RESUME_TICKS)
        ws.send(JSON.stringify({ type: 'resume', resume: resumeToken, mapRevision: game.mapRevision, parkour: !!game.map?.parkour,
          movementEpoch: state?.movementEpoch, firstSeq: inputs[0]?.seq,
          movement: encodeResumeMovement(inputs) }))
        return
      }
      lastServerSnapshot = performance.now()
      if (activeServer) sendAccountMessage(ws, { type: 'join', server: activeServer, name: joinedAlias })
      else if (pendingJoin) sendAccountMessage(ws, pendingJoin)
      else requestProfile()
    })
    const receive = data => {
      if (socket !== ws) return
      const message = JSON.parse(data)
      if (message.type === 'keepalive') return ws.send(JSON.stringify({ type: 'keepalive', id: message.id }))
      if (message.type === 'servers') { drawServers(message.servers); if (!pendingJoin) joinError.textContent = moderationNotice || ''; if (message.stats) lobbyStats.textContent = formatStats(message.stats) }
      if (message.type === 'resumed') {
        sessionSocket = ws
        resumeSnapshotAfter = message.snapshotAfter ?? -1
        lastServerSnapshot = performance.now()
        clearPredictedBlocks = true
        scheduleSessionRenewal(ws, message.expiresAt)
        while (pendingInputs.length && pendingInputs[0].seq <= resumeThrough) pendingInputs.shift()
      }

      if (message.type === 'resume_failed') {
        resumeToken = null
        receivedMapSnapshot = false
        sendAccountMessage(ws, { type: 'join', server: activeServer, name: joinedAlias })
      }
      if (message.type === 'session_renewed') scheduleSessionRenewal(ws, message.expiresAt)
      if (message.type === 'command_result') {
        for (const line of message.message.split('\n')) addChatLine(line)
      }
      if (message.type === 'admin_status') {
        joinedAdmin = message.admin === true
        if (!joinedAdmin) recorder.stop()
        updateCompletions()
      }
      if (message.type === 'editor_selection' && local.creative && message.parkour === !!game.map?.parkour) {
        local.creativeSlots ??= Array(9).fill(0)
        local.creativeSlots[message.slot] = message.block
        setSlot(message.slot)
      }
      if (message.type === 'editor_palette' && message.parkour === !!game.map?.parkour) {
        editorPaletteIds = message.blocks
        renderEditorPalette()
      }
      if (message.type === 'moderation_removed') {
        sessionStorage.setItem('kbffaModerationNotice', message.message)
        allowUnload = true
        location.reload()
        return
      }
      if (message.type === 'error') {
        pendingJoin = null
        finishWorldLoad()
        if (renameScreen.classList.contains('show')) showRenameError(message.message)
        else joinError.textContent = message.message
      }
      if (message.type === 'profile') {
        applyProfile(message)
        closeRename()
      }

      if (message.type === 'joined') {
        sessionSocket = ws
        resumeSnapshotAfter = null
        pendingJoin = null
        joinedAccount = message.accountId ?? null
        resumeToken = message.resume ?? null
        joinedAdmin = message.admin === true
        activeMapVote = submittedMapVote = null
        updateMapVote()
        local.spectator = false
        local.killStreak = 0
        local.act.attack = false
        attackView = null
        local.burning = false
        local.spectatorSpeed = 4
        local.creative = false
        local.creativeSlots = null
        local.flying = false
        activeServer = message.server
        beginWorldLoad(activeServer)
        if (Number.isFinite(message.expiresAt)) scheduleSessionRenewal(ws, message.expiresAt)
        serverArenaVersion = message.arenaVersion ?? arenaAssetVersion
        arenaAssetVersion ??= serverArenaVersion
        ensureArenaAssets()
        lastNetworkSnapshot = performance.now()
        lastServerSnapshot = lastNetworkSnapshot
        receivedMapSnapshot = false
        game.players.delete(local.id); local.id = message.playerId; local.name = message.name || playerName.value.trim(); local.stats = message.stats; game.players.set(local.id, local)
        online = true; started = true; menu.style.display = 'none'; joinError.textContent = ''
        if (settings.killMsg && !local.stats?.unlockedKillMsgs?.includes(settings.killMsg)) {
          settings.killMsg = 0
          saveSettings()
        }
        if (settings.placeBlock !== 'sandstone' && !local.stats?.unlockedBlocks?.includes(ID[settings.placeBlock])) {
          commitLoadout(null, 'sandstone')
        } else sendLoadout()
        sendSkin()
      }
      if (online && message.type === 'snapshot') {
        const recovering = resumeSnapshotAfter !== null
        if (recovering && message.time <= resumeSnapshotAfter) return
        lastServerSnapshot = performance.now()
        syncSnapshot(message)
        if (recovering && receivedMapSnapshot) {
          resumeSnapshotAfter = null
          lastInputAckAt = performance.now()
          for (const r of pendingInputs) ws.send(JSON.stringify({ type: 'input', mapRevision: game.mapRevision, ...r }))
        }
        lastServerSnapshot = performance.now()
        if (receivedMapSnapshot) { connectionStatus.hidden = true }
      }
      if (message.type === 'block_purchase') {
        if (message.error) blockShopStatus.textContent = message.error
        else {
          local.stats = message.stats
          commitLoadout(null, message.block)
          refreshChestSel()
          playSound('ui_click', { volume: 0.35 })
        }
      }
      if (message.type === 'kill_msg_purchase') {
        if (message.error) killMsgStatus.textContent = message.error
        else {
          local.stats = message.stats
          settings.killMsg = message.category
          saveSettings()
          refreshKillMsgs()
          playSound('ui_click', { volume: 0.35 })
        }
      }
      if (message.type === 'all_stats') {
        allPlayerStats = message.players || []
        leaderboardStatus = message.error || ''
        renderStatsList()
      }
      if (message.type === 'skin') {
        const model = models.get(message.playerId)
        if (model && game.players.get(message.playerId)?.skinRevision === message.revision) {
          if (model.mat.map !== skin) model.mat.map.dispose()
          model.mat.map = skinTexture(message.pixels) || skin
          model.overlay.map = model.mat.map
          model.skinRevision = message.revision
        }
      }
    }
    ws.addEventListener('message', ({ data }) => {
      if (typeof data === 'string') return receive(data)
      inflate ??= openInflate(ws, receive)
      inflate.write(data).catch(() => {})
    })
    ws.addEventListener('close', () => {
      clearTimeout(openTimer)
      setTimeout(() => {
        inflate?.close().catch(() => {})
        if (socket === ws) reconnect()
      }, 100)
    })
  }
  const reconnect = () => {
    const old = socket
    socket = null
    sessionSocket = null
    old?.close()
    clearTimeout(renewSessionTimer)
    if (activeServer) {
      if (!resumeToken) {
        receivedMapSnapshot = false
        connectionStatus.hidden = false
        connectionStatus.textContent = 'Connecting...'
      }
    } else joinError.textContent = 'Connecting to server...'
    clearTimeout(reconnectTimer)
    reconnectTimer = setTimeout(() => {
      connect()
    }, resumeToken && performance.now() - lastServerSnapshot < QUIET_RECONNECT_MS ? 250 : 1000)
  }
  connect()
  addEventListener('online', () => {
    if (socket?.readyState === WebSocket.OPEN && performance.now() - lastServerSnapshot <= SNAPSHOT_STALL_MS) return
    clearTimeout(reconnectTimer)
    const old = socket
    socket = null
    sessionSocket = null
    old?.close()
    connect()
  })
  addEventListener('pagehide', () => {
    if (socket?.readyState !== WebSocket.OPEN || !resumeToken) return
    socket.send(JSON.stringify({ type: 'leave' }))
    resumeToken = null
  })
  joinServer.addEventListener('click', joinSelected)
  refreshServers.addEventListener('click', () => {
    if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify({ type: 'list' }))
  })
  statsButton.addEventListener('click', () => {
    if (lobbyStatsEl.classList.contains('show')) return lobbyStatsEl.classList.remove('show')
    if (socket?.readyState === WebSocket.OPEN) sendAccountMessage(socket, { type: 'list', name: playerName.value.trim(), personal: true })
  })

  // Raw (unaccelerated) mouse input gives steadier mouse look; fall back to a
  // normal lock where the browser does not support it.
  let lockPending = false
  const lockPointer = async () => {
    if (!canvas.requestPointerLock || lockPending || document.pointerLockElement === canvas) return
    lockPending = true
    try {
      if (touchDevice) await canvas.requestPointerLock()
      else await canvas.requestPointerLock({ unadjustedMovement: true })
    } catch (error) {
      if (!touchDevice && error.name === 'NotSupportedError') {
        try { await canvas.requestPointerLock() } catch {}
      }
    } finally {
      lockPending = false
    }
  }
  const setSlot = (n) => {
    if (local.spectator) return
    const previous = local.slot
    game.setSlot(local, ((n % 9) + 9) % 9)
    if (local.creative) {
      const def = BLOCK_DEFS[editorBlockId(local)]
      hud.showHotbarLabel(def ? { label: def.name.replaceAll('_', ' ') } : null)
      return
    }
    if (local.slot !== previous) hud.showHotbarLabel(game.map?.parkour ? null : C.HOTBAR[local.slot])
  }

  const CHAT_W = 320
  const chatTrim = []
  const recentChat = []
  let chatScroll = 0
  let chatNewSince = false
  let chatHistPos = 0
  let chatHistBuf = ''
  const chatSbMain = document.createElement('div')
  const chatSbEdge = document.createElement('div')
  chatSbMain.className = chatSbEdge.className = 'chat-sb'
  chatLog.append(chatSbMain, chatSbEdge)
  const chatPerPage = () => (chatOpen ? 20 : Math.max(1, Math.min(20, settings.chatLength)))
  const wrapChat = (text) => {
    const out = []
    let rest = parseStyled(String(text))
    let wrapped = false
    for (;;) {
      let i = 0
      let w = wrapped ? 4 : 0
      while (i < rest.length) {
        const cw = glyphsWidth([rest[i]])
        if (w + cw > CHAT_W) break
        w += cw
        i++
      }
      if (i >= rest.length) {
        out.push({ glyphs: rest, wrapped })
        break
      }
      let sp = -1
      for (let k = i; k >= 0; k--) {
        if (rest[k].ch === ' ') {
          sp = k
          break
        }
      }
      if (sp > 0) {
        out.push({ glyphs: rest.slice(0, sp), wrapped })
        rest = rest.slice(sp + 1)
      } else {
        const cut = Math.max(1, i)
        out.push({ glyphs: rest.slice(0, cut), wrapped })
        rest = rest.slice(cut)
      }
      wrapped = true
    }
    return out
  }
  const mcGlyphs = (glyphs) => {
    const c = makeGlyphCanvas(glyphs, true)
    c.style.width = `calc(${c.width}px * var(--s))`
    c.style.height = `calc(${c.height}px * var(--s))`
    c.style.imageRendering = 'pixelated'
    return c
  }
  const scrollChat = (dir) => {
    chatScroll += dir
    const max = chatTrim.length - chatPerPage()
    if (chatScroll > max) chatScroll = max
    if (chatScroll <= 0) {
      chatScroll = 0
      chatNewSince = false
    }
    updateChat()
  }
  let visibleChatLines = new Set()
  const updateChat = () => {
    const s = guiS()
    const top = settings.chatPosition.startsWith('top')
    const right = settings.chatPosition.endsWith('right')
    const bgOp = Math.max(0, Math.min(100, settings.chatOpacity)) / 100
    const textOp = Math.max(0, Math.min(100, settings.chatTextOpacity)) / 100 * 0.9 + 0.1
    chatBox.classList.toggle('chat-box-top', top)
    const per = chatPerPage()
    const now = performance.now()
    const n = Math.max(0, Math.min(chatTrim.length - chatScroll, per))
    const visibleLines = new Set()
    let count = 0
    for (let i = n - 1; i >= 0; i--) {
      const ln = chatTrim[i + chatScroll]
      let a = 1
      if (!chatOpen) {
        const t = Math.max(0, Math.min(1, (1 - (now - ln.at) / 50 / 200) * 10))
        a = t * t
      }
      if (a <= 1e-5) continue
      const st = ln.el.style
      visibleLines.add(ln.el)
      if (!visibleChatLines.has(ln.el)) st.display = 'block'
      st.left = right ? '' : '0'
      st.right = right ? '0' : ''
      if (top) {
        st.bottom = ''
        st.top = `calc(${14 + count * 9}px * var(--s))`
      } else {
        st.top = ''
        st.bottom = `calc(${40 + i * 9}px * var(--s))`
      }
      st.background = `rgba(0,0,0,${a * bgOp})`
      ln.el.firstChild.style.opacity = a * textOp
      count++
    }
    for (const line of visibleChatLines) {
      if (!visibleLines.has(line)) line.style.display = 'none'
    }
    visibleChatLines = visibleLines
    const total = chatTrim.length
    const chatHeight = count * 9
    const virtual = total * 9
    if (chatOpen && total > 0 && virtual !== chatHeight && count > 0) {
      const off = Math.trunc(chatScroll * chatHeight / total)
      const barH = Math.trunc(chatHeight * chatHeight / virtual)
      const gh = Math.ceil(innerHeight / s)
      const alpha = off - (gh - 40) > 0 ? 170 / 255 : 96 / 255
      const col = chatNewSince ? '204,51,51' : '51,51,170'
      const place = (el, x, w, color) => {
        el.style.display = 'block'
        el.style.width = `calc(${w}px * var(--s))`
        el.style.height = `calc(${barH}px * var(--s))`
        el.style.background = `rgba(${color},${alpha})`
        el.style.left = right ? '' : `calc(${x}px * var(--s))`
        el.style.right = right ? `calc(${332 - x - w}px * var(--s))` : ''
        if (top) {
          el.style.bottom = ''
          el.style.top = `calc(${14 + chatHeight - off - barH}px * var(--s))`
        } else {
          el.style.top = ''
          el.style.bottom = `calc(${40 + off}px * var(--s))`
        }
      }
      place(chatSbMain, 328, 2, col)
      place(chatSbEdge, 329, 1, '204,204,204')
    } else {
      chatSbMain.style.display = chatSbEdge.style.display = 'none'
    }
  }
  const applyChatSettings = () => {
    updateChat()
    renderChatInput()
  }
  const addChatLine = (text) => {
    const parts = wrapChat(String(text))
    const now = performance.now()
    for (const p of parts) {
      if (chatOpen && chatScroll > 0) {
        chatNewSince = true
        chatScroll++
      }
      const el = document.createElement('div')
      el.className = 'chat-line'
      el.appendChild(mcGlyphs(p.wrapped ? [{ ch: ' ', color: '#ffffff', bold: false, italic: false, underline: false, strike: false }, ...p.glyphs] : p.glyphs))
      el.style.display = 'none'
      chatLog.appendChild(el)
      chatTrim.unshift({ el, at: now })
    }
    while (chatTrim.length > 100) chatTrim.pop().el.remove()
    const max = chatTrim.length - chatPerPage()
    if (chatScroll > max) chatScroll = Math.max(0, max)
    updateChat()
  }
  let chatFocusAt = 0
  let chatViewKey = ''
  let chatViewText = null
  let completion = null
  let completionKey = ''
  let completionIndex = -1
  let completionPreview = null
  const renderCompletions = () => {
    chatSuggestions.replaceChildren()
    chatSuggestions.hidden = !completion
    chatInput.removeAttribute('aria-activedescendant')
    if (!completion) return
    const first = Math.max(0, completionIndex - 5)
    for (const [offset, match] of completion.matches.slice(first, first + 6).entries()) {
      const index = first + offset
      const row = document.createElement('div')
      row.id = `chatSuggestion${index}`
      row.setAttribute('role', 'option')
      row.setAttribute('aria-selected', String(index === completionIndex))
      row.setAttribute('aria-label', match)
      row.appendChild(mcText(match, index === completionIndex ? '#ffff55' : '#ffffff'))
      row.addEventListener('mousedown', event => event.preventDefault())
      row.addEventListener('click', () => applyCompletion(match))
      chatSuggestions.appendChild(row)
      if (index === completionIndex) chatInput.setAttribute('aria-activedescendant', row.id)
    }
  }
  const updateCompletions = () => {
    const caret = chatInput.selectionStart
    if (completionPreview) {
      if (chatOpen && completionPreview.value === chatInput.value
        && completionPreview.caret === caret && caret === chatInput.selectionEnd
        && completionPreview.admin === joinedAdmin) return
      completionPreview = null
      completionKey = null
    }
    const next = chatOpen && caret === chatInput.selectionEnd
      ? chatCompletion(chatInput.value, caret, game.players.values(), joinedAdmin, !!game.map?.parkour)
      : null
    const key = next ? JSON.stringify(next) : ''
    if (key === completionKey) return
    completionKey = key
    completion = next
    completionIndex = -1
    renderCompletions()
  }
  const applyCompletion = (match, keepSuggestions = false) => {
    const { start, end } = completion
    const suffix = chatInput.value.slice(end)
    const replace = match + (suffix.startsWith(' ') ? '' : ' ')
    chatInput.setRangeText(replace, start, end, 'end')
    if (suffix.startsWith(' ')) chatInput.setSelectionRange(start + match.length + 1, start + match.length + 1)
    if (keepSuggestions) {
      completion.end = start + match.length
      completionPreview = { value: chatInput.value, caret: chatInput.selectionStart, admin: joinedAdmin }
      renderCompletions()
    } else if (completionPreview) {
      completionPreview = null
      completionKey = null
    }
    chatFocusAt = performance.now()
    renderChatInput()
  }
  const renderChatInput = () => {
    if (!chatOpen) return
    updateCompletions()
    const s = guiS()
    const v = chatInput.value
    const ss = chatInput.selectionStart ?? v.length
    const se = chatInput.selectionEnd ?? v.length
    const caretIdx = chatInput.selectionDirection === 'backward' ? ss : se
    const caretPx = textWidth(v.slice(0, caretIdx))
    const viewW = Math.ceil(innerWidth / s) - 4
    const scrollX = Math.max(0, caretPx + (caretIdx >= v.length ? 6 : 1) - viewW)
    const blink = Math.floor((performance.now() - chatFocusAt) / 300) % 2 === 0
    const key = `${v}|${ss}|${se}|${scrollX}|${blink}|${s}`
    if (key === chatViewKey) return
    chatViewKey = key
    if (!chatViewText || chatViewText.v !== v) chatViewText = { v, c: mcText(v, '#e0e0e0') }
    chatView.replaceChildren()
    const t = chatViewText.c
    t.style.position = 'absolute'
    t.style.top = '0'
    t.style.left = `calc(${-scrollX}px * var(--s))`
    chatView.appendChild(t)
    if (ss !== se) {
      const x0 = textWidth(v.slice(0, Math.min(ss, se)))
      const x1 = textWidth(v.slice(0, Math.max(ss, se)))
      const sel = document.createElement('div')
      sel.className = 'chat-sel'
      sel.style.left = `calc(${x0 - scrollX}px * var(--s))`
      sel.style.width = `calc(${x1 - x0}px * var(--s))`
      chatView.appendChild(sel)
    }
    if (blink) {
      const caret = document.createElement('div')
      caret.className = 'chat-caret'
      caret.style.left = `calc(${caretPx - scrollX}px * var(--s))`
      if (caretIdx >= v.length) {
        caret.style.width = 'calc(5px * var(--s))'
        caret.style.height = 'calc(1px * var(--s))'
        caret.style.top = 'calc(8px * var(--s))'
      }
      chatView.appendChild(caret)
    }
  }
  for (const ev of ['input', 'keyup', 'keydown', 'click', 'select', 'focus']) {
    chatInput.addEventListener(ev, () => {
      chatFocusAt = performance.now()
      chatViewKey = ''
      renderChatInput()
    })
  }
  setInterval(() => {
    if (chatOpen) renderChatInput()
    if (chatTrim.length) updateChat()
  }, 50)
  const moveInHistory = (dir) => {
    const max = recentChat.length
    const np = Math.max(0, Math.min(max, chatHistPos + dir))
    if (np === chatHistPos) return
    if (np === max) {
      chatHistPos = max
      chatInput.value = chatHistBuf
    } else {
      if (chatHistPos === max) chatHistBuf = chatInput.value
      chatInput.value = recentChat[np]
      chatHistPos = np
    }
    const end = chatInput.value.length
    chatInput.setSelectionRange(end, end)
  }
  addEventListener('wheel', (e) => {
    if (!chatOpen) return
    e.preventDefault()
    const dir = -Math.sign(e.deltaY)
    scrollChat(Math.trunc(dir * (e.shiftKey ? 1 : 7)))
  }, { passive: false })
  addEventListener('resize', () => { chatViewKey = ''; updateChat(); renderChatInput() })

  const isPauseLayerOpen = () => paused || options.classList.contains('show') || controls.classList.contains('show') || stats.classList.contains('show') || chatSettings.classList.contains('show') || blockPicker.classList.contains('show') || killMsgPicker.classList.contains('show') || hotbarEditor.classList.contains('show')
  const showPauseLayer = (el) => {
    tabList.setVisible(false)
    if (el !== controls && rebindAction) {
      rebindAction = null
      buildControlsList()
    }
    canvas.classList.remove('resuming')
    pause.classList.remove('show')
    options.classList.remove('show')
    controls.classList.remove('show')
    stats.classList.remove('show')
    chatSettings.classList.remove('show')
    blockPicker.classList.remove('show')
    killMsgPicker.classList.remove('show')
    hotbarEditor.classList.remove('show')
    pauseBlur.classList.add('show')
    el.classList.add('show')
  }
  const hidePauseLayers = () => {
    pause.classList.remove('show')
    options.classList.remove('show')
    controls.classList.remove('show')
    stats.classList.remove('show')
    chatSettings.classList.remove('show')
    blockPicker.classList.remove('show')
    killMsgPicker.classList.remove('show')
    hotbarEditor.classList.remove('show')
    pauseBlur.classList.remove('show')
  }

  const openChat = (initial = '') => {
    if (!started || isPauseLayerOpen()) return
    tabList.setVisible(false)
    chatOpen = true
    updateMapVote()
    suppressPause = true
    chatInput.value = initial
    chatHistPos = recentChat.length
    chatHistBuf = ''
    chatBox.classList.add('show')
    chatFocusAt = performance.now()
    chatViewKey = ''
    document.exitPointerLock?.()
    const focusChat = () => { chatInput.focus(); chatInput.setSelectionRange(initial.length, initial.length) }
    if (touchDevice) focusChat()
    else requestAnimationFrame(focusChat)
    local.act.breakHeld = false
    local.act.useHeld = false
    updateChat()
    renderChatInput()
  }
  const closeChat = (submit) => {
    const msg = chatInput.value.trim().replace(/\s+/g, ' ').slice(0, 256)
    if (submit && msg) {
      if (msg.startsWith('/')) {
        if (recentChat[recentChat.length - 1] !== msg) recentChat.push(msg)
        if (recentChat.length > 100) recentChat.shift()
      }
      if (online) {
        if (socket?.readyState === WebSocket.OPEN) {
          const command = msg.split(' ')[0].toLowerCase()
          const world = command === '/parkour' ? 'parkour'
            : (command === '/kbffa' || (joinedAdmin && ['/hub', '/lobby'].includes(command))) ? 'kbffa' : null
          if (world && world !== activeServer) beginWorldLoad(world)
          socket.send(JSON.stringify({ type: 'chat', text: msg }))
        }
      }
      else game.command(msg, local.id)
    }
    chatOpen = false
    updateMapVote()
    updateCompletions()
    chatScroll = 0
    chatNewSince = false
    chatBox.classList.remove('show')
    chatInput.blur()
    updateChat()
    if (started) {
      if (submit) startRelockPoll()
      else setTimeout(() => { if (!chatOpen && !paused && !invOpen) startRelockPoll() }, 350)
    }
  }
  const updateMapVote = () => {
    const canVote = activeMapVote !== null && activeMapVote !== submittedMapVote
    mapVoteNotice.hidden = !canVote || chatOpen
    mapVote.hidden = !canVote || !chatOpen
  }
  for (const button of mapVote.querySelectorAll('button')) {
    button.addEventListener('mousedown', event => event.preventDefault())
    button.addEventListener('click', () => {
      if (mapVote.hidden || socket?.readyState !== WebSocket.OPEN) return
      socket.send(JSON.stringify({ type: 'map_vote', vote: activeMapVote, yes: button.dataset.vote === 'yes' }))
      submittedMapVote = activeMapVote
      updateMapVote()
      if (!chatInput.value) closeChat(false)
      else chatInput.focus()
    })
  }
  const closeInventory = () => {
    invOpen = false
    hud.toggleInventory(false)
    if (blockPicker.classList.contains('show')) hidePauseLayers()
    canvas.classList.remove('blurred')
    canvas.focus({ preventScroll: true })
    canvas.classList.toggle('resuming', !touchDevice && !locked)
    // Escape releases pointer lock as well.  Keep that browser event from
    // being interpreted as a request to open the pause menu.
    suppressPause = true
    lastCloseAt = performance.now()
    startRelockPoll()
  }
  const toggleInventory = () => {
    if (invOpen) {
      closeInventory()
      return
    }
    if (!started || chatOpen || isPauseLayerOpen() || local.spectator) return
    if (local.creative) {
      invOpen = true
      suppressPause = true
      local.act.useHeld = false
      openBlockPicker()
      document.exitPointerLock?.()
      return
    }
    if (!game.map?.parkour) {
      invOpen = true
      local.act.useHeld = false
      hud.toggleInventory(true)
      if (!inventoryPreview && !inventoryPreviewUnavailable) {
        try {
          inventoryPreview = createSkinPreview(hud.inventoryPreview, localSkinTexture || skin)
        } catch {
          inventoryPreviewUnavailable = true
          hud.inventoryPreview.hidden = true
        }
      }
      canvas.classList.remove('resuming')
      canvas.classList.add('blurred')
      document.exitPointerLock?.()
    }
  }
  chatInput.addEventListener('keydown', (e) => {
    e.stopPropagation()
    if (e.isComposing) return
    updateCompletions()
    if (e.key === 'Tab' && completion) {
      e.preventDefault()
      const count = completion.matches.length
      completionIndex = completionIndex < 0 ? (e.shiftKey ? count - 1 : 0)
        : (completionIndex + (e.shiftKey ? -1 : 1) + count) % count
      applyCompletion(completion.matches[completionIndex], true)
    } else if (e.key === 'Enter') {
      closeChat(true)
    } else if (e.key === 'Escape') { e.preventDefault(); closeChat(false) }
    else if (e.key === 'ArrowUp') { e.preventDefault(); moveInHistory(-1) }
    else if (e.key === 'ArrowDown') { e.preventDefault(); moveInHistory(1) }
    else if (e.key === 'PageUp') { e.preventDefault(); scrollChat(chatPerPage() - 1) }
    else if (e.key === 'PageDown') { e.preventDefault(); scrollChat(-chatPerPage() + 1) }
  })
  chatInput.addEventListener('blur', (event) => {
    if (chatOpen && !mapVote.contains(event.relatedTarget)) {
      setTimeout(() => chatOpen && chatInput.focus(), 0)
    }
  })

  const openPause = () => {
    if (!started || !worldLoading.hidden || invOpen || chatOpen) return
    paused = true
    showPauseLayer(pause)
    document.exitPointerLock?.()
  }
  // Chrome (per the Pointer Lock spec) refuses to re-lock the pointer for
  // ~1s after the user exits it with Escape. Re-requesting during that
  // window is silently ignored - no 'pointerlockerror' event and no
  // 'pointerlockchange' event fire, so there is nothing to listen for.
  // Poll instead: keep retrying on a short interval until it actually
  // locks (or we no longer want it locked), which reliably catches the
  // moment the browser lifts the cooldown.
  let relockPoll = null
  const stopRelockPoll = () => {
    if (relockPoll) { clearInterval(relockPoll); relockPoll = null }
  }
  const tryRelock = () => {
    if (touchDevice || !started || paused || invOpen || chatOpen || locked) { stopRelockPoll(); return }
    lockPointer()
  }
  const startRelockPoll = () => {
    if (touchDevice || !started || paused || invOpen || chatOpen || locked) return
    tryRelock()
    if (!locked && !relockPoll) relockPoll = setInterval(tryRelock, 150)
  }
  for (const type of ['mousedown', 'keyup', 'touchstart']) {
    addEventListener(type, () => {
      if (started && !paused && !invOpen && !chatOpen && !locked && !isPauseLayerOpen()) tryRelock()
    }, { capture: true })
  }
  const showPlayerList = () => {
    if (!started || invOpen || chatOpen || isPauseLayerOpen()) return
    tabList.setVisible(true)
  }
  const closePlayerList = () => {
    tabList.setVisible(false)
  }
  const closePause = () => {
    paused = false
    hidePauseLayers()
    canvas.focus({ preventScroll: true })
    canvas.classList.toggle('resuming', !touchDevice && !locked)
    suppressPause = true
    lastCloseAt = performance.now()
    startRelockPoll()
  }
  btnResume.addEventListener('click', closePause)
  btnBackToServerList.addEventListener('click', () => {
    document.exitPointerLock?.()
    try { socket?.close() } catch {}
    allowUnload = true; location.reload()
  })

  const chestBox = document.getElementById('chestBox')
  const editorPalette = document.getElementById('editorPalette')
  const editorSearch = document.getElementById('editorSearch')
  const editorBlocks = document.getElementById('editorBlocks')
  const editorBlockName = document.getElementById('editorBlockName')
  const editorMore = document.getElementById('editorMore')
  let editorPaletteIds = []
  let editorVisibleCount = 72
  const sendMapEdit = (action, block) => {
    if (!local.creative) return
    if (!snapshotIsFresh()) {
      if (!receivedMapSnapshot || !local.alive || !['break', 'place', 'replace'].includes(action)) return
      const eye = local.eye()
      const look = local.look()
      const hit = raycastBlocks(world, eye.x, eye.y, eye.z, look.x, look.y, look.z, C.REACH_BLOCK, true)
      if (!hit) return
      const place = action === 'place'
      const x = hit.x + (place ? hit.nx : 0)
      const y = hit.y + (place ? hit.ny : 0)
      const z = hit.z + (place ? hit.nz : 0)
      const selected = local.creativeSlots?.[local.slot]
      if (!world.inBounds(x, y, z) || (action !== 'break' && !selected) ||
          (place && world.get(x, y, z) !== 0)) return
      if (action !== 'break' && [...game.players.values()].some(p => {
        if (!p.alive) return false
        const box = playerBox(p.pos)
        return box.minX < x + 1 && box.maxX > x && box.minY < y + 1 && box.maxY > y && box.minZ < z + 1 && box.maxZ > z
      })) return
      const key = `${x},${y},${z}`
      if (!offlineEditorBlocks.has(key)) offlineEditorBlocks.set(key, world.get(x, y, z))
      world.set(x, y, z, action === 'break' ? 0 : (game.map?.base ?? 0) + selected)
      local.swingTick = clientAnimationTick
      return
    }
    socket.send(JSON.stringify({
      type: 'map_editor', action, block, parkour: !!game.map?.parkour,
      mapRevision: game.mapRevision ?? 0, yaw: local.yaw, pitch: local.pitch, slot: local.slot
    }))
  }
  const renderEditorPalette = () => {
    if (editorPalette.hidden) return
    const query = editorSearch.value.trim().toLowerCase()
    const base = game.map?.base ?? 0
    const matches = editorPaletteIds.flatMap(block => {
      const def = BLOCK_DEFS[base + block]
      const state = (game.map?.meta?.palette?.[block] || def?.name || '').replace(/^minecraft:/, '').replaceAll('_', ' ')
      return def && state.toLowerCase().includes(query) ? [{ block, state }] : []
    })
    editorBlocks.replaceChildren()
    editorBlockName.textContent = matches.length ? 'Select a block' : query ? 'No matching blocks' : 'Loading blocks...'
    editorMore.hidden = matches.length <= editorVisibleCount
    const entries = document.createDocumentFragment()
    for (const { block, state } of matches.slice(0, editorVisibleCount)) {
      const button = document.createElement('button')
      button.type = 'button'
      button.className = 'chest-slot'
      button.classList.toggle('sel', block === local.creativeSlots?.[local.slot])
      button.title = state
      button.setAttribute('aria-label', state)
      button.appendChild(blockIcon(base + block))
      const showName = () => { editorBlockName.textContent = state }
      button.addEventListener('pointerenter', showName)
      button.addEventListener('focus', showName)
      button.addEventListener('click', () => {
        sendMapEdit('select', block)
        if (invOpen) closeInventory()
        else closePause()
      })
      entries.appendChild(button)
    }
    editorBlocks.appendChild(entries)
  }
  setPixelText(editorMore, 'Show more', 2, '#e0e0e0')
  editorMore.addEventListener('click', () => {
    const scrollTop = editorBlocks.scrollTop
    editorVisibleCount += 72
    renderEditorPalette()
    editorBlocks.scrollTop = scrollTop
  })
  editorSearch.addEventListener('input', () => {
    editorVisibleCount = 72
    editorBlocks.scrollTop = 0
    renderEditorPalette()
  })
  const blockShopBalance = document.createElement('div')
  blockShopBalance.className = 'chest-title'
  const blockShopStatus = document.createElement('div')
  blockShopStatus.className = 'chest-status'
  blockShopStatus.setAttribute('role', 'status')
  const blockGrid = document.createElement('div')
  blockGrid.className = 'chest-grid'
  chestBox.append(blockShopBalance, blockGrid, blockShopStatus)
  const chestSlots = BLOCK_CHOICES.map(name => {
    const slot = document.createElement('button')
    slot.type = 'button'
    slot.className = 'chest-slot'
    slot.appendChild(blockIcon(ID[name]))
    slot.addEventListener('click', () => {
      if (socket?.readyState !== WebSocket.OPEN) {
        blockShopStatus.textContent = 'Connect to the server to use the block shop.'
        return
      }
      blockShopStatus.textContent = ''
      socket.send(JSON.stringify({ type: 'buy_block', block: name }))
    })
    blockGrid.appendChild(slot)
    return slot
  })
  let lastShopView = ''
  const refreshChestSel = () => {
    const coins = local.stats?.coins ?? 0
    const unlocked = local.stats?.unlockedBlocks ?? []
    const view = `${coins}:${unlocked.join(',')}:${settings.placeBlock}`
    if (view === lastShopView) return
    lastShopView = view
    setPixelText(blockShopBalance, `Coins: ${coins}    Price: ${BLOCK_PRICE}`, 2, '#404040', false)
    chestSlots.forEach((slot, i) => {
      const name = BLOCK_CHOICES[i]
      const owned = name === 'sandstone' || unlocked.includes(ID[name])
      const label = `${name.replace(/_/g, ' ')} - ${owned ? 'Owned' : BLOCK_PRICE + ' coins'}`
      slot.title = label
      slot.setAttribute('aria-label', label)
      slot.classList.toggle('locked', !owned)
      slot.classList.toggle('sel', name === settings.placeBlock)
    })
  }
  const openBlockPicker = () => {
    chestBox.hidden = local.creative
    editorPalette.hidden = !local.creative
    if (local.creative) {
      editorPaletteIds = []
      editorVisibleCount = 72
      editorSearch.value = ''
      renderEditorPalette()
      sendMapEdit('palette')
    } else {
      blockShopStatus.textContent = ''
      refreshChestSel()
    }
    showPauseLayer(blockPicker)
  }
  btnChangeBlocks.addEventListener('click', () => {
    if (!game.map?.parkour) openBlockPicker()
  })
  btnBlockPickerDone.addEventListener('click', () => {
    if (invOpen) closeInventory()
    else showPauseLayer(pause)
  })

  const killMsgBox = document.getElementById('killMsgBox')
  const killMsgBalance = document.createElement('div')
  killMsgBalance.className = 'chest-title'
  const killMsgList = document.createElement('div')
  killMsgList.className = 'km-list'
  const killMsgPreview = document.createElement('div')
  killMsgPreview.className = 'km-preview'
  const killMsgStatus = document.createElement('div')
  killMsgStatus.className = 'chest-status'
  killMsgStatus.setAttribute('role', 'status')
  killMsgBox.append(killMsgBalance, killMsgList, killMsgPreview, killMsgStatus)
  const killMsgSample = (c) => c === 0
    ? 'Steve knocked Alex into the void'
    : KILL_MSG_CATEGORIES[c - 1].messages[0].replaceAll('{k}', 'Steve').replaceAll('{v}', 'Alex')
  const killMsgRows = [{ name: 'Default' }, ...KILL_MSG_CATEGORIES].map((cat, c) => {
    const row = document.createElement('button')
    row.type = 'button'
    row.className = 'km-row'
    const label = document.createElement('span')
    label.textContent = cat.name
    const tag = document.createElement('span')
    row.append(label, tag)
    const showSample = () => { killMsgPreview.textContent = killMsgSample(c) }
    row.addEventListener('pointerenter', showSample)
    row.addEventListener('focus', showSample)
    row.addEventListener('click', () => {
      killMsgStatus.textContent = ''
      const owned = c === 0 || local.stats?.unlockedKillMsgs?.includes(c)
      if (owned) {
        settings.killMsg = c
        saveSettings()
        sendLoadout()
        refreshKillMsgs()
        playSound('ui_click', { volume: 0.35 })
        return
      }
      if (socket?.readyState !== WebSocket.OPEN) {
        killMsgStatus.textContent = 'Connect to the server to buy kill messages.'
        return
      }
      socket.send(JSON.stringify({ type: 'buy_kill_msg', category: c }))
    })
    killMsgList.appendChild(row)
    return { row, tag }
  })
  let lastKillMsgView = ''
  const refreshKillMsgs = () => {
    const coins = local.stats?.coins ?? 0
    const unlocked = local.stats?.unlockedKillMsgs ?? []
    const view = `${coins}:${unlocked.join(',')}:${settings.killMsg}`
    if (view === lastKillMsgView) return
    lastKillMsgView = view
    setPixelText(killMsgBalance, `Coins: ${coins}    Price: ${KILL_MSG_PRICE}`, 2, '#404040', false)
    killMsgRows.forEach(({ row, tag }, c) => {
      const owned = c === 0 || unlocked.includes(c)
      tag.textContent = c === settings.killMsg ? 'Selected' : owned ? 'Owned' : `${KILL_MSG_PRICE} coins`
      row.classList.toggle('locked', !owned)
      row.classList.toggle('sel', c === settings.killMsg)
    })
    killMsgPreview.textContent = killMsgSample(settings.killMsg)
  }
  btnKillMsgs.addEventListener('click', () => {
    if (game.map?.parkour) return
    killMsgStatus.textContent = ''
    lastKillMsgView = ''
    refreshKillMsgs()
    showPauseLayer(killMsgPicker)
  })
  btnKillMsgDone.addEventListener('click', () => showPauseLayer(pause))

  const heBar = document.getElementById('heBar')
  const heCursor = document.getElementById('heCursor')
  let heLayout = []
  let heHeld = ''
  const heSlots = []
  const heIcon = (t) => {
    const d = defFor(t)
    return d.type === 'block' ? blockIcon(ID[d.block]) : itemIcon(d.item)
  }
  const heRender = () => {
    heSlots.forEach((s, i) => {
      s.replaceChildren()
      if (heLayout[i]) s.appendChild(heIcon(heLayout[i]))
    })
    heCursor.replaceChildren()
    if (heHeld) heCursor.appendChild(heIcon(heHeld))
    heCursor.style.display = heHeld ? 'block' : 'none'
  }
  const heClick = (i) => {
    const cur = heLayout[i]
    if (heHeld) {
      heLayout[i] = heHeld
      heHeld = cur
    } else if (cur) {
      heHeld = cur
      heLayout[i] = ''
    } else {
      return
    }
    playSound('ui_click', { volume: 0.35 })
    heRender()
  }
  for (let i = 0; i < 9; i++) {
    const s = document.createElement('div')
    s.className = 'he-slot'
    s.style.left = `calc(${3 + i * 20}px * var(--s))`
    s.addEventListener('click', () => heClick(i))
    heBar.appendChild(s)
    heSlots.push(s)
  }
  addEventListener('mousemove', (e) => {
    if (!heHeld) return
    heCursor.style.left = `calc(${e.clientX}px - 8px * var(--s))`
    heCursor.style.top = `calc(${e.clientY}px - 8px * var(--s))`
  })
  const openHotbarEditor = () => {
    heLayout = [...settings.hotbar]
    heHeld = ''
    heRender()
    showPauseLayer(hotbarEditor)
  }
  const cancelHotbarEditor = () => {
    heHeld = ''
    heRender()
    showPauseLayer(options)
  }
  btnHotbarOpen.addEventListener('click', openHotbarEditor)
  btnHotbarCancel.addEventListener('click', cancelHotbarEditor)
  btnHotbarReset.addEventListener('click', () => {
    heLayout = [...HOTBAR_DEFAULT]
    heHeld = ''
    heRender()
  })
  btnHotbarSave.addEventListener('click', () => {
    if (heHeld) {
      const empty = heLayout.indexOf('')
      if (empty >= 0) heLayout[empty] = heHeld
      heHeld = ''
    }
    commitLoadout(heLayout)
    heRender()
    showPauseLayer(options)
  })
  const renderStatsList = () => {
    const sortField = STATS_SORT_FIELDS[statsSortIndex]
    setPixelText(btnStatsSort, 'Sort: ' + sortField.label, 2, '#e0e0e0')
    let rows = allPlayerStats
    if (statsFilter === 'online') rows = rows.filter((p) => p.online)
    else if (statsFilter === 'offline') rows = rows.filter((p) => !p.online)
    rows = [...rows].sort((a, b) => (b[sortField.key] || 0) - (a[sortField.key] || 0))
    statsList.innerHTML = ''
    if (!rows.length) {
      const empty = document.createElement('div')
      empty.className = 'mc-stats-empty'
      setPixelText(empty, leaderboardStatus || 'No ranked players to show', 2, '#aaaaaa')
      statsList.appendChild(empty)
      return
    }
    for (const p of rows) {
      const row = document.createElement('div')
      row.className = 'mc-stats-row'
      const name = document.createElement('span')
      name.className = 'mc-stats-col-name mc-stats-name'
      setPixelText(name, `${p.rank}. ${p.name}`, 2, p.online ? '#55ff55' : '#aaaaaa')
      row.appendChild(name)
      const values = [
        p.kills ?? 0,
        p.deaths ?? 0,
        `${p.maxKillStreak ?? 0}/${p.deathStreak ?? 0}`,
        p.pearlsThrown ?? 0,
        p.blocksPlaced ?? 0
      ]
      for (const value of values) {
        const cell = document.createElement('span')
        cell.className = 'mc-stats-col'
        setPixelText(cell, String(value), 2, '#ffffff')
        row.appendChild(cell)
      }
      statsList.appendChild(row)
    }
  }
  const setStatsFilter = (filter) => {
    statsFilter = filter
    btnStatsOnline.classList.toggle('mc-tab-active', filter === 'online')
    btnStatsOffline.classList.toggle('mc-tab-active', filter === 'offline')
    btnStatsAll.classList.toggle('mc-tab-active', filter === 'all')
    renderStatsList()
  }
  btnStatsOnline.addEventListener('click', () => setStatsFilter('online'))
  btnStatsOffline.addEventListener('click', () => setStatsFilter('offline'))
  btnStatsAll.addEventListener('click', () => setStatsFilter('all'))
  btnStatsSort.addEventListener('click', () => {
    statsSortIndex = (statsSortIndex + 1) % STATS_SORT_FIELDS.length
    renderStatsList()
  })
  const requestLeaderboard = () => {
    allPlayerStats = []
    const connected = socket?.readyState === WebSocket.OPEN
    leaderboardStatus = connected ? 'Loading leaderboard...' : 'Waiting for the server.'
    setStatsFilter(statsFilter)
    if (connected) socket.send(JSON.stringify({ type: 'all_stats' }))
  }
  btnStats.addEventListener('click', () => {
    showPauseLayer(stats)
    requestLeaderboard()
  })
  const leaderboardButton = document.getElementById('leaderboardButton')
  mcSet(leaderboardButton, 'Leaderboard', '#e0e0e0')
  leaderboardButton.addEventListener('click', () => {
    stats.classList.add('sl-dialog', 'show')
    requestLeaderboard()
  })
  btnStatsDone.addEventListener('click', () => {
    if (stats.classList.contains('sl-dialog')) stats.classList.remove('sl-dialog', 'show')
    else showPauseLayer(pause)
  })

  const sensToDeg = (v) => {
    const f = (v / 200) * 0.6 + 0.2
    return f * f * f * 8 * 0.15
  }
  const refreshOptionsUI = () => {
    if (world.fullBright !== settings.fullBright) {
      world.fullBright = settings.fullBright
      world.markAll()
      queueFor = null
    }
    const brightLabel = settings.fullBright ? 'Full Bright: On' : 'Full Bright: Off'
    btnFullBright.setAttribute('aria-label', brightLabel)
    btnFullBright.setAttribute('aria-pressed', String(settings.fullBright))
    setPixelText(btnFullBright, brightLabel, 2, '#e0e0e0')
    const fpsLabel = settings.showFps ? 'Show FPS: On' : 'Show FPS: Off'
    btnShowFps.setAttribute('aria-label', fpsLabel)
    btnShowFps.setAttribute('aria-pressed', String(settings.showFps))
    setPixelText(btnShowFps, fpsLabel, 2, '#e0e0e0')
    const bobLabel = settings.viewBobbing ? 'View Bobbing: On' : 'View Bobbing: Off'
    btnViewBobbing.setAttribute('aria-label', bobLabel)
    btnViewBobbing.setAttribute('aria-pressed', String(settings.viewBobbing))
    setPixelText(btnViewBobbing, bobLabel, 2, '#e0e0e0')
    setPixelText(btnToggleSprint, 'Sprint: ' + (settings.toggleSprint ? 'Toggle' : 'Hold'), 2, '#e0e0e0')
    setPixelText(btnGuiScale, 'GUI Scale: ' + (settings.guiScale === 0 ? 'Auto' : settings.guiScale), 2, '#e0e0e0')
    sldSens.querySelector('.mc-slider-fill').style.setProperty('--p', settings.mouseSens / 200)
    setPixelText(sldSens.querySelector('.mc-slider-label'), 'Sensitivity: ' + settings.mouseSens + '%', 2, '#ffffff')
    const fovPct = ((settings.fov - 30) / (110 - 30)) * 100
    sldFov.querySelector('.mc-slider-fill').style.setProperty('--p', fovPct / 100)
    setPixelText(sldFov.querySelector('.mc-slider-label'), 'FOV: ' + settings.fov, 2, '#ffffff')
    sldVolume.querySelector('.mc-slider-fill').style.setProperty('--p', settings.masterVolume / 100)
    setPixelText(sldVolume.querySelector('.mc-slider-label'), 'Volume: ' + settings.masterVolume + '%', 2, '#ffffff')
  }
  // Cycles Auto -> 1 -> 2 ... up to the largest scale that fits the window.
  btnGuiScale.addEventListener('click', () => {
    const max = maxGuiScale()
    settings.guiScale = settings.guiScale >= max ? 0 : settings.guiScale + 1
    saveSettings()
    hud.resize()
    refreshOptionsUI()
  })
  btnShowFps.addEventListener('click', () => {
    settings.showFps = !settings.showFps
    saveSettings()
    refreshOptionsUI()
  })
  btnViewBobbing.addEventListener('click', () => {
    settings.viewBobbing = !settings.viewBobbing
    saveSettings()
    refreshOptionsUI()
  })
  btnFullBright.addEventListener('click', () => {
    settings.fullBright = !settings.fullBright
    saveSettings()
    refreshOptionsUI()
  })
  btnToggleSprint.addEventListener('click', () => {
    settings.toggleSprint = !settings.toggleSprint
    saveSettings()
    refreshOptionsUI()
  })
  const bindSlider = (el, get, set, onChange = refreshOptionsUI) => {
    let dragging = false
    const apply = (clientX) => {
      const r = el.getBoundingClientRect()
      const gs = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--s')) || 1
      const t = Math.max(0, Math.min(1, (clientX - r.left - 4 * gs) / (r.width - 8 * gs)))
      set(t)
      onChange()
    }
    el.addEventListener('mousedown', (e) => {
      dragging = true
      apply(e.clientX)
    })
    addEventListener('mousemove', (e) => {
      if (dragging) apply(e.clientX)
    })
    addEventListener('mouseup', () => {
      if (dragging) saveSettings()
      dragging = false
    })
  }
  bindSlider(
    sldSens,
    () => settings.mouseSens,
    (t) => (settings.mouseSens = Math.round(t * 200))
  )
  bindSlider(
    sldFov,
    () => settings.fov,
    (t) => (settings.fov = Math.round(30 + t * (110 - 30)))
  )
  bindSlider(
    sldVolume,
    () => settings.masterVolume,
    (t) => (settings.masterVolume = Math.round(t * 100))
  )

  const refreshChatSettingsUI = () => {
    btnChatTL.classList.toggle('mc-tab-active', settings.chatPosition === 'top-left')
    btnChatTR.classList.toggle('mc-tab-active', settings.chatPosition === 'top-right')
    btnChatBL.classList.toggle('mc-tab-active', settings.chatPosition === 'bottom-left')
    btnChatBR.classList.toggle('mc-tab-active', settings.chatPosition === 'bottom-right')
    sldChatLen.querySelector('.mc-slider-fill').style.setProperty('--p', (settings.chatLength - 4) / (20 - 4))
    setPixelText(sldChatLen.querySelector('.mc-slider-label'), 'Chat Length: ' + settings.chatLength, 2, '#ffffff')
    sldChatTextOpacity.querySelector('.mc-slider-fill').style.setProperty('--p', settings.chatTextOpacity / 100)
    setPixelText(sldChatTextOpacity.querySelector('.mc-slider-label'), 'Text Opacity: ' + settings.chatTextOpacity + '%', 2, '#ffffff')
    sldChatOpacity.querySelector('.mc-slider-fill').style.setProperty('--p', settings.chatOpacity / 100)
    setPixelText(sldChatOpacity.querySelector('.mc-slider-label'), 'BG Opacity: ' + settings.chatOpacity + '%', 2, '#ffffff')
    applyChatSettings()
  }
  const setChatPosition = (pos) => {
    settings.chatPosition = pos
    saveSettings()
    refreshChatSettingsUI()
  }
  btnChatTL.addEventListener('click', () => setChatPosition('top-left'))
  btnChatTR.addEventListener('click', () => setChatPosition('top-right'))
  btnChatBL.addEventListener('click', () => setChatPosition('bottom-left'))
  btnChatBR.addEventListener('click', () => setChatPosition('bottom-right'))
  bindSlider(
    sldChatLen,
    () => settings.chatLength,
    (t) => (settings.chatLength = Math.round(4 + t * (20 - 4))),
    refreshChatSettingsUI
  )
  bindSlider(
    sldChatOpacity,
    () => settings.chatOpacity,
    (t) => (settings.chatOpacity = Math.round(t * 100)),
    refreshChatSettingsUI
  )
  bindSlider(
    sldChatTextOpacity,
    () => settings.chatTextOpacity,
    (t) => (settings.chatTextOpacity = Math.round(t * 100)),
    refreshChatSettingsUI
  )
  btnChatSettingsOpen.addEventListener('click', () => {
    refreshChatSettingsUI()
    showPauseLayer(chatSettings)
  })
  btnChatSettingsDone.addEventListener('click', () => showPauseLayer(options))
  applyChatSettings()

  btnOptions.addEventListener('click', () => {
    refreshOptionsUI()
    showPauseLayer(options)
  })
  btnOptionsDone.addEventListener('click', () => showPauseLayer(pause))
  btnResetSettings.addEventListener('click', () => {
    resetSettings()
    hud.resize()
    refreshOptionsUI()
    refreshChatSettingsUI()
    buildControlsList()
  })

  const buildControlsList = () => {
    controlsList.innerHTML = ''
    for (const action in ACTION_LABELS) {
      const row = document.createElement('div')
      row.className = 'ctrl-row'
      const label = document.createElement('span')
      label.className = 'ctrl-label'
      setPixelText(label, ACTION_LABELS[action], 2, '#d8d8d8')
      const key = document.createElement('button')
      key.className = 'ctrl-key'
      key.setAttribute('aria-label', `${ACTION_LABELS[action]}: ${keyLabel(settings.keys[action])}`)
      key.disabled = action === 'chat' || action === 'command'
      setPixelText(key, keyLabel(settings.keys[action]), 2, '#e0e0e0')
      key.addEventListener('click', () => {
        if (rebindAction) return
        rebindAction = action
        setPixelText(key, '> ' + keyLabel(settings.keys[action]) + ' <', 2, '#ffffa0')
        key.classList.add('listening')
      })
      row.appendChild(label)
      row.appendChild(key)
      controlsList.appendChild(row)
    }
  }
  buildControlsList()
  btnControls.addEventListener('click', () => showPauseLayer(controls))
  btnControlsDone.addEventListener('click', () => showPauseLayer(pause))

  if (new URLSearchParams(location.search).has('studio')) {
    window.showDirectoryPicker = undefined
    import('./kbffa/studio.js').then((m) => m.start({
      world,
      game,
      local,
      recorder,
      isAdmin: () => joinedAdmin,
      resetDirector: () => director?.reset(),
      send: (message) => socket?.send(JSON.stringify(message)),
      join: () => {
        playerName.value = 'Cam_' + Date.now().toString(36).slice(-6)
        selectEntry('kbffa')
        joinSelected()
      }
    }))
  }
  addEventListener('keydown', (e) => {
    if (e.code === 'F9') {
      e.preventDefault()
      if (!e.repeat) recorder.toggle()
    }
    if (e.code === 'F5' || ((e.ctrlKey || e.metaKey) && (e.code === 'KeyW' || e.code === 'KeyR'))) e.preventDefault()
  }, true)
  addEventListener('beforeunload', (e) => {
    if (!started || allowUnload) return
    e.preventDefault()
    e.returnValue = ''
  })
  const canSwim = () => game.map?.parkour && local.alive && !local.creative && !local.spectator
    && (world.fluidFlags(local.pos) & 6) === 2
  const toggleSwimming = () => {
    if (!canSwim()) return false
    swimToggled = !swimToggled
    lastWaterContact = performance.now()
    return true
  }

  const queueAttack = () => {
    local.act.attack = true
    if (online && receivedMapSnapshot) {
      attackView = {
        tick: game.time,
        blend: Math.min(1, (performance.now() - lastNetworkSnapshot) / 50),
        yaw: local.yaw,
        pitch: local.pitch
      }
    }
  }

  const onInputDown = (e) => {
    if (skinDialog.open) return
    if (stats.classList.contains('sl-dialog')) {
      if (e.code === 'Escape') stats.classList.remove('sl-dialog', 'show')
      return
    }
    if (sprintKeyHeld && e.code !== settings.keys.sprint) sprintCombo = true
    if (rebindAction) {
      e.preventDefault()
      if (e.repeat) return
      if (e.code === 'KeyT' || e.code === 'Slash' || e.code === 'F5') {
        const key = controlsList.querySelector('.listening')
        setPixelText(key, 'Key reserved', 2, '#ffffa0')
        return
      }
      if (e.code !== 'Escape') {
        const prev = settings.keys[rebindAction]
        for (const other in settings.keys) {
          if (other !== rebindAction && settings.keys[other] === e.code) settings.keys[other] = prev === e.code ? '' : prev
        }
        settings.keys[rebindAction] = e.code
      }
      rebindAction = null
      document.activeElement?.blur?.()
      saveSettings()
      buildControlsList()
      return
    }
    if (chatOpen) return
    if (e.code === settings.keys.inventory && (!isPauseLayerOpen() || invOpen)) {
      if (e.target === editorSearch) return
      e.preventDefault()
      if (!e.repeat) toggleInventory()
      return
    }
    if (e.code === 'Escape') {
      e.preventDefault()
      if (e.repeat) { e.preventDefault(); return }
      if (invOpen) {
        e.preventDefault()
        closeInventory()
      } else if (hotbarEditor.classList.contains('show')) {
        cancelHotbarEditor()
      } else if (blockPicker.classList.contains('show') || killMsgPicker.classList.contains('show')) {
        showPauseLayer(pause)
      } else if (options.classList.contains('show')) {
        showPauseLayer(pause)
      } else if (controls.classList.contains('show')) {
        showPauseLayer(options)
      } else if (paused) {
        closePause()
      } else if (started) {
        openPause()
      }
      return
    }
    if (isPauseLayerOpen()) return
    if (e.code === 'F5' && started && !invOpen) {
      if (!e.repeat) perspective = (perspective + 1) % 3
      return
    }
    if (started && !paused && !invOpen && !chatOpen && !locked) startRelockPoll()
    if (settings.keys.playerList && e.code === settings.keys.playerList) {
      if (!started || (!locked && !touchDevice) || invOpen) return
      e.preventDefault()
      if (!e.repeat) showPlayerList()
      return
    }
    if (e.key === '/' || e.code === 'Slash' || e.code === settings.keys.command) {
      e.preventDefault()
      openChat('/')
      return
    }
    if (e.code === 'KeyT' || e.key === 't' || e.key === 'T' || e.code === settings.keys.chat) {
      e.preventDefault()
      openChat()
      return
    }

    if (invOpen) {
      if (!e.repeat) {
        for (let n = 1; n <= 9; n++) {
          if (e.code === settings.keys['hotbar' + n]) {
            e.preventDefault()
            hud.swapInventoryItemTo(n - 1)
            break
          }
        }
      }
      return
    }
    if (e.repeat) return
    if ((locked || touchDevice) && (e.code === 'ControlLeft' || e.code === settings.keys.sprint) && toggleSwimming()) {
      e.preventDefault()
      return
    }
    if (e.code === settings.keys.jump) registerJumpTap()
    if (local.creative && e.code === 'KeyB' && !Object.values(settings.keys).includes(e.code)) {
      e.preventDefault()
      toggleInventory()
      return
    }
    keys[e.code] = true
    if (e.code === settings.keys.forward && !settings.toggleSprint) {
      const now = performance.now()
      if (now - lastW < 300) local.act.sprintTap = true
      lastW = now
    }
    if (e.code === settings.keys.sprint) {
      if (settings.toggleSprint) {
        sprintKeyHeld = true
        sprintCombo = false
      } else {
        local.act.sprintTap = true
      }
    }
    for (let n = 1; n <= 9; n++) {
      if (e.code === settings.keys['hotbar' + n]) setSlot(n - 1)
    }
    if ((locked || touchDevice) && !local.spectator && e.code === settings.keys.attack) {
      if (local.creative) sendMapEdit('break')
      else queueAttack()
      local.swingTick = clientAnimationTick
    }
    if ((locked || touchDevice) && !local.spectator && e.code === settings.keys.use) {
      if (local.creative) sendMapEdit(keys[settings.keys.sneak] ? 'replace' : 'place')
      else {
        local.act.useHeld = true
        local.act.useClick = true
        parkourUseTarget = parkourAim
      }
    }
    if (locked && [settings.keys.jump, settings.keys.sprint].includes(e.code)) e.preventDefault()
  }
  const onInputUp = (e) => {
    if (e.code === settings.keys.forward && keys[e.code]) {
      sprintStopPending = true
      local.wantSprint = false
    }
    if (e.code === settings.keys.sprint && !settings.toggleSprint) {
      sprintStopPending = true
      local.wantSprint = false
    }
    keys[e.code] = false
    if (e.code === settings.keys.use) local.act.useHeld = false
    if (e.code === settings.keys.playerList) closePlayerList()
    if (e.code === settings.keys.sprint && sprintKeyHeld) {
      sprintKeyHeld = false
      if (!sprintCombo && settings.toggleSprint && document.hasFocus()) {
        sprintToggled = !sprintToggled
        if (sprintToggled) local.act.sprintTap = true
        else {
          local.wantSprint = false
          sprintStopPending = true
        }
      }
    }
  }
  addEventListener('keydown', onInputDown)
  addEventListener('keyup', onInputUp)
  addEventListener('blur', () => {
    sprintKeyHeld = false
    tabList.setVisible(false)
    for (const k in keys) keys[k] = false
  })

  const mobileMouseLive = () => touchDevice && started && worldLoading.hidden &&
    !paused && !tabList.visible && !isPauseLayerOpen() && !chatOpen && !invOpen
  let mouseLookDrag = null
  canvas.addEventListener('pointerdown', (e) => {
    if (!mobileMouseLive() || locked || e.pointerType !== 'mouse') return
    if (e.button === 0) lockPointer()
    if (e.button === 2) {
      mouseLookDrag = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: false }
      canvas.setPointerCapture(e.pointerId)
    }
  })
  canvas.addEventListener('click', () => {
    if (!touchDevice && !locked && worldLoading.hidden && !isPauseLayerOpen() && !chatOpen && !invOpen) lockPointer()
  })
  document.addEventListener('pointerlockchange', () => {
    const wasLocked = locked
    locked = document.pointerLockElement === canvas
    if (!locked && !wasLocked) return
    if (locked) {
      stopRelockPoll()
      canvas.classList.remove('resuming')
      started = true
      if (!touchDevice) {
        try { navigator.keyboard?.lock?.(["Escape", "KeyW", "KeyR", "F5"])?.catch?.(() => {}) } catch {}
      }
      hidePauseLayers()
      paused = false
      menu.style.display = 'none'
    } else {
      closePlayerList()
      local.act.breakHeld = false
      local.act.useHeld = false
      menu.style.display = started ? 'none' : 'flex'
      if (started && !invOpen && !chatOpen && !suppressPause && performance.now() - lastCloseAt > 700) {
        paused = true
        showPauseLayer(pause)
      }
    }
    suppressPause = false
  })
  const mouseLook = (dx, dy) => {
    const sens = sensToDeg(settings.mouseSens)
    local.yaw += ((dx * sens) * Math.PI) / 180
    local.pitch = Math.max(-Math.PI / 2, Math.min(Math.PI / 2, local.pitch + ((dy * sens) * Math.PI) / 180))
  }
  addEventListener('mousemove', (e) => {
    if ((!locked && !canvas.classList.contains('resuming')) || invOpen || isPauseLayerOpen() || chatOpen) return
    mouseLook(e.movementX, e.movementY)
  })
  const mouseInput = (e) => ({ code: 'Mouse' + e.button, key: '', repeat: false, preventDefault: () => e.preventDefault() })
  canvas.addEventListener('pointermove', (e) => {
    if (mouseLookDrag?.id !== e.pointerId || !mobileMouseLive() || locked || !(e.buttons & 2)) return
    const dx = e.clientX - mouseLookDrag.x
    const dy = e.clientY - mouseLookDrag.y
    if (!dx && !dy) return
    mouseLookDrag.moved = true
    mouseLookDrag.x = e.clientX
    mouseLookDrag.y = e.clientY
    mouseLook(dx, dy)
  })
  for (const event of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    canvas.addEventListener(event, (e) => {
      if (mouseLookDrag?.id !== e.pointerId) return
      const { moved } = mouseLookDrag
      mouseLookDrag = null
      if (event === 'pointerup' && !moved && mobileMouseLive() && !locked) {
        const input = mouseInput(e)
        onInputDown(input)
        onInputUp(input)
      }
    })
  }
  let swallowClick = false
  addEventListener('mousedown', (e) => {
    swallowClick = false
    if (rebindAction) {
      e.stopPropagation()
      swallowClick = e.button === 0
      onInputDown(mouseInput(e))
      return
    }
    if (e.button === 1 || e.button > 2) e.preventDefault()
    if (e.button === 1 && locked && local.creative && !chatOpen && !invOpen && !isPauseLayerOpen()) {
      sendMapEdit('pick')
      return
    }
    if (e.button === 2 && mouseLookDrag && !locked) return
    if (locked || invOpen || (mobileMouseLive() && e.target === canvas && !e.sourceCapabilities?.firesTouchEvents)) onInputDown(mouseInput(e))
  }, true)
  addEventListener('mouseup', (e) => {
    if (e.button > 2) e.preventDefault()
    onInputUp(mouseInput(e))
  }, true)
  addEventListener('click', (e) => {
    if (!swallowClick) return
    swallowClick = false
    e.preventDefault()
    e.stopPropagation()
  }, true)
  addEventListener('contextmenu', (e) => e.preventDefault())
  addEventListener(
    'wheel',
    (e) => {
      if ((!locked && !(mobileMouseLive() && e.target === canvas)) || !e.deltaY) return
      // One slot per wheel notch. Trackpads/high-resolution wheels send many
      // small deltas, so accumulate them rather than stepping once per event.
      const unit = e.deltaMode === 1 ? 1 : e.deltaMode === 2 ? 1 : 100
      if (Math.sign(wheelAcc) !== Math.sign(e.deltaY)) wheelAcc = 0
      wheelAcc += e.deltaY / unit
      const steps = Math.trunc(wheelAcc)
      if (steps !== 0) {
        wheelAcc -= steps
        if (local.spectator) local.spectatorSpeed = Math.max(0, Math.min(10, local.spectatorSpeed - steps))
        else setSlot(local.slot + Math.sign(steps))
      }
    },
    { passive: true }
  )

  let touchJumpQueued = false
  let lastCreativeJump = -Infinity
  let flightToggleQueued = false
  const registerJumpTap = () => {
    if (!local.creative) return
    const now = performance.now()
    if (now - lastCreativeJump <= 350) {
      flightToggleQueued = !flightToggleQueued
      lastCreativeJump = -Infinity
    } else {
      lastCreativeJump = now
    }
  }
  const touch = mountTouchControls(canvas, {
    look(dx, dy) {
      const sensitivity = 0.0045 * settings.mouseSens / 100
      local.yaw += dx * sensitivity
      local.pitch = Math.max(-Math.PI / 2, Math.min(Math.PI / 2, local.pitch + dy * sensitivity))
    },
    press(action) {
      if (action === 'sprint' && toggleSwimming()) return
      if (action === 'jump') {
        touchJumpQueued = true
        registerJumpTap()
      }
      else if (action === 'attack') {
        if (local.creative) sendMapEdit('break')
        else queueAttack()
        local.swingTick = clientAnimationTick
      } else if (action === 'use') {
        if (local.creative) sendMapEdit(touch.held('sneak') ? 'replace' : 'place')
        else local.act.useClick = true
      }
    },
    chat: () => openChat(),
    camera: () => { perspective = (perspective + 1) % 3 },
    pause: openPause,
    players: showPlayerList,
    closePlayers: closePlayerList,
    inventory: toggleInventory,
    sendChat: () => closeChat(true),
    cancelChat: () => closeChat(false)
  })
  if (touchDevice && window.visualViewport) {
    const positionKeyboard = () => {
      const viewport = window.visualViewport
      const offset = Math.max(0, innerHeight - viewport.height - viewport.offsetTop)
      document.documentElement.style.setProperty('--touch-keyboard', offset + 'px')
    }
    window.visualViewport.addEventListener('resize', positionKeyboard)
    window.visualViewport.addEventListener('scroll', positionKeyboard)
  }
  if (touchDevice) hud.slots.forEach((slot, index) => {
    slot.s.addEventListener('pointerdown', event => {
      if (event.pointerType !== 'touch' || !started || tabList.visible || invOpen || chatOpen || isPauseLayerOpen()) return
      event.preventDefault()
      setSlot(index)
    })
  })

  const canPlayInput = () => started && worldLoading.hidden && (touchDevice ? !tabList.visible : locked) && !invOpen && !chatOpen && !isPauseLayerOpen()
  const pollInput = () => {
    const i = local.input
    const k = settings.keys
    const inputLive = canPlayInput()
    if (touchDevice && !local.creative && !local.spectator) {
      local.act.useHeld = inputLive && (touch.held('use') || !!keys[k.use])
      if (inputLive && touch.held('attack') && clientAnimationTick % 5 === 0) {
        queueAttack()
        local.swingTick = clientAnimationTick
      }
    }
    i.fwd = inputLive ? touch.fwd || ((keys[k.forward] ? 1 : 0) - (keys[k.back] ? 1 : 0)) : 0
    i.strafe = inputLive ? touch.strafe || ((keys[k.left] ? 1 : 0) - (keys[k.right] ? 1 : 0)) : 0
    i.jump = inputLive && (!!keys[k.jump] || touchJumpQueued || touch.held('jump'))
    touchJumpQueued = false
    i.sneak = inputLive && (!!keys[k.sneak] || touch.held('sneak'))
    const now = performance.now()
    const wet = canSwim()
    if (wet) lastWaterContact = now
    if (now - lastWaterContact > 300) swimToggled = false
    i.swim = inputLive && wet && swimToggled
    if (!inputLive) {
      local.act.useHeld = false
      local.wantSprint = false
    }
    const sprintHeld = settings.toggleSprint ? sprintToggled || sprintKeyHeld : keys[k.sprint]
    if (!wet && (sprintHeld || touch.held('sprint')) && i.fwd > 0 && !i.sneak) local.act.sprintTap = true
    const rec = {
      fwd: i.fwd,
      strafe: i.strafe,
      jump: i.jump,
      toggleFlight: inputLive && local.creative && flightToggleQueued,
      spectatorSpeed: local.spectatorSpeed,
      sneak: i.sneak,
      chatTyping: chatOpen,
      swim: i.swim,
      yaw: local.yaw,
      pitch: local.pitch,
      slot: local.slot,
      sprint: local.act.sprintTap,
      stopSprint: sprintStopPending
    }
    sprintStopPending = false
    flightToggleQueued = false
    return rec
  }

  const onlineTick = (rec) => {
    const now = performance.now()
    const silence = now - lastServerSnapshot
    const inputStalled = resumeSnapshotAfter === null && pendingInputs.length && now - lastInputAckAt > SNAPSHOT_STALL_MS
    if (socket && (socket === sessionSocket ? silence > SNAPSHOT_STALL_MS || inputStalled :
      now - linkStarted > RECONNECT_TIMEOUT_MS)) reconnect()
    const fresh = snapshotIsFresh()
    if (!fresh) {
      if (receivedMapSnapshot && silence > QUIET_RECONNECT_MS && connectionStatus.hidden) {
        connectionStatus.hidden = false
        connectionStatus.textContent = 'Connecting...'
      }
      if (!receivedMapSnapshot) return
    }
    const act = local.act
    const useClick = !local.spectator && act.useClick
    act.useClick = false
    if (useClick) act.usePending = true
    if (!fresh && useClick && game.map?.parkour) local.swingTick = clientAnimationTick
    const slotType = game.map?.parkour || local.creative || local.spectator ? undefined : C.HOTBAR[local.slot]?.type
    if (slotType !== 'block') act.usePending = false
    let target = null
    if (local.alive && (locked || touchDevice) && !game.map?.parkour && (useClick || act.useHeld || act.usePending)) {
      const eye = local.eye()
      const d = local.look()
      target = raycastBlocks(world, eye.x, eye.y, eye.z, d.x, d.y, d.z, C.REACH_BLOCK)
    }
    if (game.map?.parkour && !local.creative && local.alive && (locked || touchDevice) && useClick) {
      const eye = local.eye()
      const d = local.look()
      const h = parkourUseTarget || raycastOutline(world, [eye.x, eye.y, eye.z], [d.x, d.y, d.z], C.REACH_BLOCK, outlineBoxes)
      if (h) target = { x: h.x, y: h.y, z: h.z, nx: 0, ny: 0, nz: 0 }
    }
    parkourUseTarget = null
    if (local.alive && target && slotType === 'block' && (act.useHeld || act.usePending) && local.useDelay === 0) {
      act.usePending = false
      predictPlace(target)
    } else if (local.useDelay === 0 && slotType === 'block' && (act.useHeld || act.usePending) && local.alive) {
      local.useDelay = 4
      act.usePending = false
    }
    rec.attack = !local.spectator && act.attack
    if (rec.attack && attackView) rec.attackView = attackView
    attackView = null
    act.attack = false
    rec.useHeld = !local.spectator && act.useHeld
    rec.useClick = useClick
    rec.target = target
    rec.placeSeq = placeSeq
    rec.seq = ++inputSeq
    const drawingBow = slotType === 'bow' && rec.useHeld && (local.bowTicks >= 0 || local.arrows > 0)
    if (fresh && !pendingInputs.length) lastInputAckAt = now
    pendingInputs.push(fresh ? { ...rec, drawingBow } : {
      ...rec, attack: false, attackView: undefined, useHeld: false, useClick: false, target: null, drawingBow: false
    })
    if (pendingInputs.length > (fresh ? NORMAL_INPUT_HISTORY : RESUME_TICKS)) pendingInputs.shift()
    if (fresh) socket.send(JSON.stringify({ type: 'input', mapRevision: game.mapRevision ?? 0, ...rec }))
    const voidY = game.map?.parkour ? -16 : C.VOID_Y
    if (local.alive && local.pos.y >= voidY) {
      applyFlightToggle(rec.toggleFlight)
      game.move(local, fresh, drawingBow)
      if (!fresh && local.pos.y < voidY) {
        const state = previousNetworkPlayers.get(local.id)
        if (state) {
          Object.assign(local.pos, state.pos)
          Object.assign(local.prev, state.pos)
          Object.assign(local.vel, { x: 0, y: 0, z: 0 })
        }
      }
    }
  }

  const hurtCam = { time: 0, yaw: 0 }
  const hurtQa = new THREE.Quaternion()
  const hurtQz = new THREE.Quaternion()
  const hurtQb = new THREE.Quaternion()
  const AXIS_Y = new THREE.Vector3(0, 1, 0)
  const AXIS_Z = new THREE.Vector3(0, 0, 1)
  const name = (id) => (game.players.get(id) ? game.players.get(id).name : '?')
  const arrowSplashes = []
  let blastFrames
  const makeBlastFrames = () => {
    const lobes = [[0, 0, 1], [-0.75, -0.25, 0.6], [0.65, -0.45, 0.7], [0.55, 0.65, 0.55], [-0.5, 0.7, 0.6]]
    return Array.from({ length: 8 }, (_, frame) => {
      const canvas = document.createElement('canvas')
      canvas.width = canvas.height = 20
      const ctx = canvas.getContext('2d')
      const scale = 3 + frame * 0.48
      const shade = 255 - frame * 14
      for (let y = 0; y < 20; y++) {
        for (let x = 0; x < 20; x++) {
          const edge = Math.min(...lobes.map(([dx, dy, radius]) =>
            Math.hypot((x - 9.5) / scale - dx, (y - 9.5) / scale - dy) / radius))
          if (edge >= 1 || (frame >= 4 && edge < (frame - 3) * 0.15)) continue
          const light = edge < 0.75 ? shade : shade - 52
          ctx.fillStyle = `rgb(${light}, ${light}, ${light})`
          ctx.fillRect(x, y, 1, 1)
        }
      }
      const texture = new THREE.CanvasTexture(canvas)
      texture.colorSpace = THREE.SRGBColorSpace
      texture.magFilter = texture.minFilter = THREE.NearestFilter
      return texture
    })
  }
  const updateArrowSplashes = () => {
    const now = performance.now()
    for (let i = arrowSplashes.length - 1; i >= 0; i--) {
      const { sprite, start, lifetime, mapKey } = arrowSplashes[i]
      const progress = (now - start) / lifetime
      if (progress >= 1 || game.mapKey !== mapKey) {
        scene.remove(sprite)
        sprite.material.dispose()
        arrowSplashes.splice(i, 1)
      } else {
        sprite.visible = progress >= 0
        if (sprite.visible) sprite.material.map = blastFrames[Math.floor(progress * blastFrames.length)]
      }
    }
  }
  const showArrowBlast = (x, y, z) => {
    const dx = x - local.pos.x, dy = y - local.pos.y, dz = z - local.pos.z
    const distance = Math.hypot(dx, dy, dz)
    if (distance < 48) {
      const pan = -(dx * Math.cos(local.yaw) + dz * Math.sin(local.yaw)) / Math.max(1, distance)
      playSound('tnt_blast', { volume: 0.85 * (1 - distance / 48) ** 2, pitch: 0.9 + Math.random() * 0.2, pan })
    }
    blastFrames ??= makeBlastFrames()
    const now = performance.now()
    const offset = () => (Math.random() - Math.random()) * 3.5
    for (let tick = 0; tick < 8; tick++) {
      for (let i = 0; i < 6; i++) {
        const shade = 0.55 + Math.random() * 0.45
        const material = new THREE.SpriteMaterial({
          map: blastFrames[0], color: new THREE.Color().setScalar(shade), alphaTest: 0.5, toneMapped: false
        })
        const sprite = new THREE.Sprite(material)
        sprite.position.set(x + offset(), y + offset(), z + offset())
        if (tick === 0 && i === 0) sprite.position.set(x, y, z)
        sprite.scale.setScalar(3.8 * (1 - tick / 16))
        sprite.visible = tick === 0
        scene.add(sprite)
        arrowSplashes.push({ sprite, start: now + tick * 50, lifetime: 300 + Math.floor(Math.random() * 4) * 50, mapKey: game.mapKey })
      }
    }
  }
  const surfaceSound = (id) => {
    const block = id && BLOCK_DEFS[id + (game.map?.parkour ? game.map.base : 0)]
    if (!block) return null
    if (block.step) return block.step
    if (/_(log|wood|planks|stem|hyphae|fence|trapdoor)$/.test(block.name)) return 'wood'
    if (/grass|leaves|moss/.test(block.name)) return 'grass'
    if (/_wool$|_carpet$/.test(block.name)) return 'wool'
    if (/^(red_)?sand$/.test(block.name)) return 'sand'
    if (/dirt|gravel/.test(block.name)) return 'gravel'
    return 'stone'
  }
  const handleEvents = () => {
    for (const ev of game.events) {
      if (director && recorder.active) director.notify(ev, window.__studio?.view()?.id ?? local.id)
      // The local player's action sounds play without distance attenuation.
      if (ev.id === local.id) {
        if (ev.type === 'water_enter' || ev.type === 'water_splash') playWaterSplash(ev.type === 'water_splash')
        if (ev.type === 'fall_small' || ev.type === 'fall_big') {
          playSound(ev.type)
          const material = surfaceSound(ev.block)
          if (material) playSound((material === 'metal' ? 'stone' : material) + '_step', { volume: 0.5, pitch: 0.75 })
        }
        if (ev.type === 'hurt') {
          hurtCam.time = 10
          hurtCam.yaw = Number.isFinite(ev.angle) ? ev.angle - (local.yaw * 180) / Math.PI : 0
          playSound('player_hurt', { volume: 0.7 })
        }
        if (ev.type === 'step') {
          const material = surfaceSound(ev.block)
          if (material) {
            const metal = material === 'metal'
            playSound((metal ? 'stone' : material) + '_step', {
              pitch: metal ? 1.5 : 1,
              volume: material === 'mud' ? 0.11 : 0.22
            })
          }
        }
        if (ev.type === 'block_break') playSound(`${ev.sound}_break`, { volume: 0.5 })
        if (!online && ev.type === 'block_place') playSound(`${ev.sound}_place`, { volume: 0.5 })
        if (ev.type === 'bow_shoot') playSound('bow_shoot', { volume: 0.7, pitch: 0.8 + ev.power * 0.4 })
        if (ev.type === 'pearl_throw') playSound('pearl_throw', { volume: 0.5, pitch: 1.15 })
        if (ev.type === 'arrow_hit') playSound('bow_hit', { volume: 0.6 })
        if (ev.type === 'arrow_hit_player') playSound('arrow_hit_player', { volume: 0.18, pitch: 0.45 })
        if (ev.type === 'teleport') playSound('teleport', { volume: 0.6 })
        if (ev.type === 'plate_place') playSound('grass_place', { volume: 0.35, pitch: 0.8 })
        if (ev.type === 'launch') playSound('pressure_plate', { volume: 0.3, pitch: 0.75 })
      }
      if (ev.type === 'arrow_splash' && !game.map?.parkour && Array.isArray(ev.extra)) {
        showArrowBlast(...ev.extra)
      }
      if (ev.type === 'hurt' && ev.id !== local.id) {
        const victim = game.players.get(ev.id)
        if (victim) {
          const dx = victim.pos.x - local.pos.x
          const dy = victim.pos.y - local.pos.y
          const dz = victim.pos.z - local.pos.z
          const distance = Math.hypot(dx, dy, dz)
          if (distance < 16) {
            const pan = -(dx * Math.cos(local.yaw) + dz * Math.sin(local.yaw)) / Math.max(1, distance)
            playSound('player_hurt', { volume: 0.35 * (1 - distance / 16) ** 2, pan })
          }
        }
        const hm = models.get(ev.id)
        if (hm) hm.amp = 1.5
      }
      if (ev.type === 'death') {
        if (ev.killer === local.id) playSound('arrow_hit_player', { volume: 0.18, pitch: 0.45 })
        const victim = ev.victimName ?? name(ev.victim)
        const killer = ev.killer != null ? ev.killerName ?? name(ev.killer) : null
        const custom = killer && Array.isArray(ev.killMsg) ? formatKillMsg(ev.killMsg[0], ev.killMsg[1], killer, victim) : null
        const line = custom ?? (killer ? `\u00a7a${killer}\u00a7f knocked \u00a7c${victim}\u00a7f into the void` : `\u00a7c${victim}\u00a7f fell into the void`)
        addChatLine(line)
      }
      if (ev.type === 'chat') {
        addChatLine(ev.text)
        if (ev.sound === 'bounty_xp') playSound(ev.sound, { volume: 0.65 })
      }
    }
    game.events.length = 0
  }

  let fovMod = 1
  let fovModOld = 1
  const render = (alpha, dt) => {
    if (game.map?.parkour) {
      parkour.flush({ base: game.map.base, local, chat: addChatLine, atlas, material: chunkMat })
      animationTime += dt
      if (animationTime >= 0.15 && worldLoading.hidden) {
        animationTime = 0
        atlas.animate(renderer, ++animationFrame)
      }
    }
    syncPlates()
    const networkAlpha = online ? Math.min(1, (performance.now() - lastNetworkSnapshot) / 50) : alpha
    syncProjectiles(networkAlpha)
    updateArrowSplashes()
    syncPlayers(networkAlpha, dt, alpha)
    if (!game.map?.parkour) bountyPosters.sync(game.players.values(), skinImageOf)
    if (flameTexture) {
      const frameCount = Math.round(1 / flameTexture.repeat.y)
      const frame = Math.floor(performance.now() / 50) % frameCount
      flameTexture.offset.y = (frameCount - 1 - frame) / frameCount
    }
    // The local player is predicted every game tick, so it can use the same
    // smooth fixed-timestep interpolation as offline play.  Remote players
    // use their received network interpolation in syncPlayers above.
    const mount = online && local.horse ? parkour.entityPosition(local.horse) : null
    let ex = mount ? mount.x : lerp(local.prev.x, local.pos.x, alpha)
    let ey = mount ? mount.y + 0.9 : lerp(local.prev.y, local.pos.y, alpha)
    let ez = mount ? mount.z : lerp(local.prev.z, local.pos.z, alpha)
    const camDecay = Math.exp(-dt * 12)
    camOffset.x *= camDecay
    camOffset.y *= camDecay
    camOffset.z *= camDecay
    ex += camOffset.x
    ey += camOffset.y
    ez += camOffset.z
    const eyeHeight = local.eyeHeight()
    renderedEyeHeight = local.swimming ? eyeHeight : lerp(renderedEyeHeight, eyeHeight, 1 - Math.exp(-22 * dt))
    const cameraY = ey + renderedEyeHeight
    ey += eyeHeight
    camera.position.set(ex, cameraY, ez)
    camera.rotation.set(-local.pitch, Math.PI - local.yaw, 0)
    if (hurtCam.time > 0) {
      const f0 = (hurtCam.time - alpha) / 10
      if (f0 > 0) {
        const f = Math.sin(f0 * f0 * f0 * f0 * Math.PI)
        const a = (hurtCam.yaw * Math.PI) / 180
        hurtQa.setFromAxisAngle(AXIS_Y, -a)
        hurtQz.setFromAxisAngle(AXIS_Z, (f * 14 * Math.PI) / 180)
        hurtQb.setFromAxisAngle(AXIS_Y, a)
        camera.quaternion.multiply(hurtQa.multiply(hurtQz).multiply(hurtQb))
      }
    }
    if (tabList.visible) tabList.update([...game.players.values()], !!game.map?.parkour, skinImageOf)
    const fov = settings.fov * lerp(fovModOld, fovMod, alpha)
    if (Math.abs(camera.fov - fov) > 0.01) {
      camera.fov = fov
      camera.updateProjectionMatrix()
    }
    const bob = bobTransform(alpha)
    updateHand(alpha, bob)
    localModel.group.visible = started && local.alive && !local.spectator && perspective !== 0
    const d = local.look()
    if (localModel.group.visible) {
      localModel.group.position.set(ex, ey - eyeHeight, ez)
      const sign = perspective === 1 ? -1 : 1
      const hit = raycastBlocks(world, ex, cameraY, ez, d.x * sign, d.y * sign, d.z * sign, 4)
      const distance = sign * (hit ? Math.max(0, hit.t - 0.18) : 4)
      camera.position.set(ex + d.x * distance, cameraY + d.y * distance, ez + d.z * distance)
      if (perspective === 2) camera.rotation.set(local.pitch, -local.yaw, 0)
    }
    let h = null
    if (local.alive && local.creative) {
      const hit = raycastBlocks(world, ex, ey, ez, d.x, d.y, d.z, C.REACH_BLOCK, true)
      if (hit) {
        const id = world.get(hit.x, hit.y, hit.z)
        const boxes = outlineBoxes(world, id)
        h = { ...hit, id, boxes: boxes.length ? boxes : [[0, 0, 0, 1, 1, 1]] }
      }
    } else if (local.alive && !local.spectator) {
      h = raycastOutline(world, [ex, ey, ez], [d.x, d.y, d.z], C.REACH_BLOCK, outlineBoxes)
    }
    parkourAim = game.map?.parkour && !local.creative ? h : null
    outline.visible = !!h
    if (h) {
      const key = h.id + JSON.stringify(h.boxes)
      if (outline.userData.key !== key) {
        outline.userData.key = key
        outline.geometry.dispose()
        outline.geometry = new THREE.BufferGeometry()
        outline.geometry.setAttribute('position', new THREE.Float32BufferAttribute(shapeEdges(h.boxes), 3))
      }
      outline.position.set(h.x + 0.5, h.y + 0.5, h.z + 0.5)
    }
    hud.update(local, game)
    const showFire = started && worldLoading.hidden && local.alive && local.burning && perspective === 0
    if (lavaFire.hidden === showFire) lavaFire.hidden = !showFire
    glintTime.value = (performance.now() % 3000) / 3000
    syncChunks()
    if (game.map?.parkour) parkour.update(dt, game.map.base)
    if (recorder.active !== recPixelRatio) {
      recPixelRatio = recorder.active
      renderer.setPixelRatio(recPixelRatio ? 1 : game.map?.parkour ? Math.min(devicePixelRatio, 1) : arenaPixelRatio)
      resize()
    }
    if (recorder.active) {
      if (window.__studio?.view() || (!local.spectator && (local.alive || director?.deathActive))) renderShort(ex, ey, ez, d, dt)
    } else if (director) {
      director.reset()
      qInit = false
    }
    // Apply bob only to the rendered view. Camera position, aiming and the
    // projection passed to the separately animated hand remain independent.
    if (bob) {
      unbobbedProjection.copy(camera.projectionMatrix)
      unbobbedProjectionInverse.copy(camera.projectionMatrixInverse)
      camera.projectionMatrix.multiply(bob)
      camera.projectionMatrixInverse.copy(camera.projectionMatrix).invert()
    }
    renderer.render(scene, camera)
    if (bob) {
      camera.projectionMatrix.copy(unbobbedProjection)
      camera.projectionMatrixInverse.copy(unbobbedProjectionInverse)
    }
    if (loadingDestination && receivedMapSnapshot && activeServer === loadingDestination) {
      if (game.map?.parkour && !parkour.fullSyncReady) {
        const now = performance.now()
        if (now >= nextParkourSync && socket?.readyState === WebSocket.OPEN) {
          socket.send(JSON.stringify({ type: 'parkour_sync' }))
          nextParkourSync = now + 1500
        }
      } else if (chunks.size > 0) {
        finishWorldLoad()
        if (!game.map?.parkour) hud.showMapTitle('Jump Down', game.map.name, 3000, '#ffcc55')
      }
    }
    if (started && perspective === 0 && local.alive) {
      // Keep the world color, but give the arm and held item their own depth buffer contents.
      handCamera.projectionMatrix.copy(camera.projectionMatrix)
      handCamera.projectionMatrixInverse.copy(camera.projectionMatrixInverse)
      renderer.autoClear = false
      renderer.clearDepth()
      renderer.render(handScene, handCamera)
      renderer.autoClear = true
    }
    billboard.render(camera)
    if (skinDialog.open) skinPreview?.render(dt)
    if (invOpen) inventoryPreview?.render(dt)
  }

  const idleAfter = 60_000
  const idleFrameInterval = 1000 / 15
  let last = performance.now()
  let lastActivity = last
  let lastRender = last
  let nextIdleRender = 0
  let acc = 0
  let fpsStart = 0
  let fpsFrames = 0
  const markActivity = () => { lastActivity = performance.now() }
  for (const event of ['keydown', 'keyup', 'pointerdown', 'pointermove', 'pointerup', 'wheel']) {
    addEventListener(event, markActivity, { capture: true, passive: true })
  }
  document.addEventListener('visibilitychange', () => {
    fpsStart = 0
    markActivity()
    if (document.hidden) return
    acc = 0
    last = performance.now()
    lastRender = last
    setTimeout(() => {
      if (!document.hidden && online && socket && performance.now() - lastServerSnapshot > SNAPSHOT_STALL_MS) reconnect()
    }, 1500)
  })
  const frame = (now) => {
    requestAnimationFrame(frame)
    touch.update(!started || !worldLoading.hidden || isPauseLayerOpen() ? '' : chatOpen ? 'chat' : invOpen ? 'inventory' : tabList.visible ? 'players' : 'play')
    const dt = Math.min(now - last, 250)
    last = now
    acc += dt
    while (acc >= 50) {
      const rec = pollInput()
      if (rec.fwd || rec.strafe || rec.jump || rec.sneak || local.act.useHeld) lastActivity = now
      const beforeX = local.pos.x
      const beforeZ = local.pos.z
      clientAnimationTick++
      if (!online) game.update()
      else {
        Object.assign(local.prev, local.pos)
        local.prevYaw = local.yaw
        local.prevPitch = local.pitch
        if (local.useDelay > 0) local.useDelay--
        onlineTick(rec)
        const selected = C.HOTBAR[local.slot]
        const drawRate = arenaEvent?.kind === 'rapidDraw' ? 2 : 1
        visualBowTicks = selected?.type === 'bow' && local.act.useHeld ? Math.max(0, visualBowTicks + drawRate) : -1
      }
      // Sample the local simulation between network snapshots, so reconciliation
      // corrections cannot make the rendered view jerk.
      const distance = Math.hypot(local.pos.x - beforeX, local.pos.z - beforeZ)
      const grounded = started && worldLoading.hidden && local.alive && local.onGround
        && !local.spectator && !local.flying && !local.minecart && !local.horse && !local.swimming
      const stride = grounded && distance < 1 ? distance : 0
      viewBob.previousDistance = viewBob.distance
      viewBob.previousAmount = viewBob.amount
      viewBob.distance += stride * 0.6
      viewBob.amount = lerp(viewBob.amount, Math.min(0.1, stride), 0.4)
      if (hurtCam.time > 0) hurtCam.time--
      fovModOld = fovMod
      fovMod += ((local.sprinting ? 1.15 : 1) - fovMod) * 0.5
      handleEvents()
      acc -= 50
    }
    if (started && now - lastActivity >= idleAfter) {
      if (now < nextIdleRender) return
      nextIdleRender += idleFrameInterval
      if (nextIdleRender <= now) nextIdleRender = now + idleFrameInterval
    } else {
      nextIdleRender = 0
    }
    const renderDt = Math.min(now - lastRender, 250)
    lastRender = now
    const showFps = started && settings.showFps
    if (fpsCounter.hidden === showFps) fpsCounter.hidden = !showFps
    if (!showFps) {
      fpsStart = 0
    } else if (fpsStart === 0) {
      fpsStart = now
      fpsFrames = 0
      fpsCounter.removeAttribute('aria-label')
      setPixelText(fpsCounter, '-- fps', 2, '#ffffff')
    } else {
      fpsFrames++
      const elapsed = now - fpsStart
      if (elapsed >= 500) {
        const label = `${Math.round(fpsFrames * 1000 / elapsed)} fps`
        if (fpsCounter.getAttribute('aria-label') !== label) {
          setPixelText(fpsCounter, label, 2, '#ffffff')
          fpsCounter.setAttribute('aria-label', label)
        }
        fpsStart = now
        fpsFrames = 0
      }
    }
    render(acc / 50, renderDt / 1000)
  }
  requestAnimationFrame(frame)
  document.documentElement.classList.remove('booting')
}

main().catch(error => {
  console.error(error)
  const status = document.getElementById('connectionStatus')
  status.hidden = false
  status.textContent = 'Could not load the game. Refresh to try again.'
})
