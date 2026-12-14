import * as THREE from 'three'

const V = THREE.Vector3
const lerp = (a, b, t) => a + (b - a) * t
const rand = (a, b) => a + Math.random() * (b - a)
const sign = () => (Math.random() < 0.5 ? -1 : 1)
const damp = (rate, dt) => 1 - Math.exp(-rate * dt)
const clamp01 = (v) => Math.max(0, Math.min(1, v))
const ease = (t) => t * t * (3 - 2 * t)

const GRAVITY = 26
const FOE_RANGE = 11
const KILL_DUR = 2.3
const DEATH_DUR = 1.9

const SHOTS = {
  orbit: { dur: [2.6, 3.8], still: 3, move: 1, fight: 1 },
  low: { dur: [2.2, 3.2], still: 2, move: 1.5, fight: 1 },
  track: { dur: [2.4, 3.4], still: 0.4, move: 3, fight: 0.6 },
  crane: { dur: [2.6, 3.6], still: 1.5, move: 1.5, fight: 0.4 },
  front: { dur: [2.2, 3.2], still: 1, move: 2.5, fight: 1.2 },
  shoulder: { dur: [2.4, 3.4], still: 1.5, move: 2, fight: 1.5 },
  top: { dur: [1.8, 2.6], still: 0.8, move: 0.8, fight: 0.4 },
  duel: { dur: [2.2, 3.4], still: 0, move: 0, fight: 6 }
}

export function predictPearl(world, raycastBlocks, pr, voidY) {
  let x = pr.pos.x
  let y = pr.pos.y
  let z = pr.pos.z
  let vx = pr.vel.x
  let vy = pr.vel.y
  let vz = pr.vel.z
  for (let i = 0; i < 300; i++) {
    const sp = Math.hypot(vx, vy, vz)
    if (sp < 1e-6) return null
    const dx = vx / sp
    const dy = vy / sp
    const dz = vz / sp
    const hit = raycastBlocks(world, x, y, z, dx, dy, dz, sp)
    if (hit) return { x: x + dx * hit.t, y: y + dy * hit.t, z: z + dz * hit.t, nx: hit.nx, ny: hit.ny, nz: hit.nz, ticks: i }
    x += vx
    y += vy
    z += vz
    vx *= 0.99
    vy = vy * 0.99 - 0.03
    vz *= 0.99
    if (y < voidY - 40) return null
  }
  return null
}

export function createDirector(world, raycastBlocks, voidY) {
  const T = new V()
  const pos = new V()
  const look = new V()
  const want = new V()
  const wantLook = new V()
  const head = new V(0, 0, 1)
  const vel = new V()
  const chest = new V()
  const last = new V()
  const tmp = new V()
  const tmp2 = new V()
  const mid = new V()
  const foeV = new V()
  const side = new V()
  const up = new V(0, 1, 0)
  const out = { pos, look, up, fov: 75, roll: 0, transition: null, fade: 0, respawn: false, body: null, shakeX: 0, shakeY: 0, shakeZ: 0, rollShake: 0 }
  const foeMap = new Map()
  let ready = false
  let shot = null
  let recent = []
  let clock = 0
  let fov = 75
  let fovS = 75
  let roll = 0
  let rollS = 0
  let pearl = null
  let pearlLook = new V()
  let impact = 0
  let kick = 0
  let rollKick = 0
  let fallT = 0
  let fallCd = 0
  let foeNear = false
  let foeId = null
  let kill = null
  let dying = null

  const reset = () => {
    ready = false
    shot = null
    recent = []
    pearl = null
    clock = 0
    impact = 0
    kick = 0
    rollKick = 0
    fallT = 0
    fallCd = 0
    foeNear = false
    foeId = null
    kill = null
    dying = null
    foeMap.clear()
  }

  const startKill = (id) => {
    const e = foeMap.get(id)
    if (!e) return
    const v = e.vel.length()
    const k = v > 70 ? 70 / v : 1
    kill = { pos: e.pos.clone(), vel: e.vel.clone().multiplyScalar(k), age: 0 }
  }

  const startDeath = () => {
    if (!ready || dying) return
    const v = vel.clone()
    if (v.y > 3) v.y = 3
    dying = { t: 0, dur: DEATH_DUR, pos: T.clone(), vel: v, flip: sign(), started: false }
    kill = null
    pearl = null
  }

  const notify = (ev, localId) => {
    if (!ev) return
    if (ev.type === 'hurt' && ev.id === localId) {
      impact = Math.max(impact, 1)
      kick = Math.max(kick, 0.6)
      rollKick = sign() * 0.08
    } else if (ev.type === 'melee_hit' && ev.id === localId) {
      impact = Math.max(impact, 0.55)
      kick = Math.max(kick, 1)
    } else if (ev.type === 'arrow_hit' && ev.id === localId) {
      impact = Math.max(impact, 0.4)
      kick = Math.max(kick, 0.7)
    } else if (ev.type === 'fall_big' && ev.id === localId) {
      impact = Math.max(impact, 0.8)
      kick = Math.max(kick, 0.5)
    } else if (ev.type === 'launch' && ev.id === localId) {
      kick = Math.min(kick, -0.9)
    } else if (ev.type === 'teleport' && ev.id === localId) {
      impact = Math.max(impact, 0.3)
    } else if (ev.type === 'death') {
      if (ev.victim === localId) startDeath()
      else if (ev.killer === localId && !dying) startKill(ev.victim)
    }
  }

  const pickShot = (moving, fighting) => {
    const names = Object.keys(SHOTS).filter((n) => !recent.includes(n))
    let total = 0
    const weights = names.map((n) => {
      const w = fighting ? SHOTS[n].fight : moving ? SHOTS[n].move : SHOTS[n].still
      total += w
      return w
    })
    let name = names[0]
    if (total > 0) {
      let r = Math.random() * total
      for (let i = 0; i < names.length; i++) {
        r -= weights[i]
        if (r <= 0 && weights[i] > 0) {
          name = names[i]
          break
        }
      }
    }
    recent.push(name)
    if (recent.length > 2) recent.shift()
    const [a, b] = SHOTS[name].dur
    return { type: name, t: 0, dur: rand(a, b), dir: sign(), a0: rand(0, Math.PI * 2), flip: sign() }
  }

  const clearFrom = (ox, oy, oz) => {
    const dx = want.x - ox
    const dy = want.y - oy
    const dz = want.z - oz
    const len = Math.hypot(dx, dy, dz)
    if (len < 1e-3) return
    const hit = raycastBlocks(world, ox, oy, oz, dx / len, dy / len, dz / len, len)
    if (hit) {
      const d = Math.max(0.7, hit.t - 0.35)
      want.set(ox + (dx / len) * d, oy + (dy / len) * d, oz + (dz / len) * d)
    }
  }

  const trackFoes = (dt, list) => {
    if (list) {
      for (const f of list) {
        tmp2.set(f.x, f.y + 1, f.z)
        let e = foeMap.get(f.id)
        if (!e) {
          e = { pos: tmp2.clone(), vel: new V(), seen: clock }
          foeMap.set(f.id, e)
        } else {
          if (dt > 0) {
            tmp.copy(tmp2).sub(e.pos).divideScalar(dt)
            e.vel.lerp(tmp, damp(10, dt))
          }
          e.pos.copy(tmp2)
          e.seen = clock
        }
      }
    }
    let best = null
    let bestId = null
    let bd = FOE_RANGE * FOE_RANGE
    for (const [id, e] of foeMap) {
      const age = clock - e.seen
      if (age > 4) {
        foeMap.delete(id)
        continue
      }
      if (age > 0.25) continue
      const d = e.pos.distanceToSquared(T)
      if (d < bd) {
        bd = d
        best = e
        bestId = id
      }
    }
    if (best) {
      if (!foeNear || foeId !== bestId) foeV.copy(best.pos)
      else foeV.lerp(best.pos, damp(14, dt))
      foeNear = true
      foeId = bestId
    } else foeNear = false
  }

  const compute = (s) => {
    const u = clamp01(s.t / s.dur)
    up.set(0, 1, 0)
    roll = 0
    side.set(-head.z * s.flip, 0, head.x * s.flip)
    switch (s.type) {
      case 'orbit': {
        const a = s.a0 + s.dir * 0.6 * s.t
        const r = lerp(4.8, 3.3, ease(u))
        want.set(T.x + Math.cos(a) * r, T.y + lerp(0.6, 1.7, u), T.z + Math.sin(a) * r)
        wantLook.set(T.x, T.y + 0.1, T.z)
        fov = lerp(72, 66, u)
        break
      }
      case 'low': {
        const r = lerp(4.2, 2.4, ease(u))
        want.set(T.x + head.x * r + side.x * 0.9, T.y - 0.75, T.z + head.z * r + side.z * 0.9)
        wantLook.set(T.x, T.y + 0.5, T.z)
        fov = lerp(88, 66, ease(u))
        roll = s.flip * 0.07
        break
      }
      case 'track': {
        want.set(T.x + side.x * 4.4 + vel.x * 0.12, T.y + 0.5, T.z + side.z * 4.4 + vel.z * 0.12)
        wantLook.set(T.x + vel.x * 0.2, T.y + 0.1, T.z + vel.z * 0.2)
        fov = 70
        break
      }
      case 'crane': {
        const h = lerp(4, 10, ease(u))
        want.set(T.x - head.x * lerp(6, 9, u), T.y + h, T.z - head.z * lerp(6, 9, u))
        wantLook.set(T.x, T.y - 0.4, T.z)
        fov = 82
        break
      }
      case 'front': {
        const r = lerp(3.4, 4.4, u)
        want.set(T.x + head.x * r, T.y + 0.4, T.z + head.z * r)
        wantLook.set(T.x, T.y + 0.2, T.z)
        fov = 70
        break
      }
      case 'shoulder': {
        want.set(T.x - head.x * 2.3 + side.x * 0.95, T.y + 0.9, T.z - head.z * 2.3 + side.z * 0.95)
        wantLook.set(T.x + head.x * 9, T.y + 0.1, T.z + head.z * 9)
        fov = lerp(82, 72, u)
        break
      }
      case 'top': {
        want.set(T.x + head.x * 0.01, T.y + lerp(11, 6, ease(u)), T.z + head.z * 0.01)
        wantLook.set(T.x, T.y, T.z)
        up.set(head.x, 0, head.z)
        roll = s.dir * u * 0.5
        fov = 80
        break
      }
      case 'arrival': {
        const a = s.a0 + s.dir * 1.1 * s.t
        const r = lerp(4.2, 2.2, ease(u))
        want.set(T.x + Math.cos(a) * r, T.y - 0.2 + u * 0.8, T.z + Math.sin(a) * r)
        wantLook.set(T.x, T.y + 0.1, T.z)
        fov = lerp(76, 60, ease(u))
        break
      }
      case 'duel': {
        mid.set((T.x + foeV.x) / 2, (T.y + foeV.y) / 2 + 0.2, (T.z + foeV.z) / 2)
        const dx = foeV.x - T.x
        const dz = foeV.z - T.z
        const len = Math.hypot(dx, dz) || 1
        const d = Math.max(4.2, len * 0.9 + 3.2) - 0.8 * ease(u)
        want.set(mid.x - (dz / len) * s.flip * d, mid.y + 0.9 + lerp(0.4, 1.2, u), mid.z + (dx / len) * s.flip * d)
        wantLook.copy(mid)
        fov = lerp(74, 66, ease(u)) + Math.min(len, 10) * 0.8
        roll = s.flip * 0.03
        break
      }
      case 'fall': {
        want.set(T.x + side.x * 3.4 - head.x * 1.2, T.y + 3.6 - u * 1.2, T.z + side.z * 3.4 - head.z * 1.2)
        wantLook.set(T.x, T.y - 0.6, T.z)
        fov = lerp(78, 70, u)
        roll = s.flip * 0.05
        break
      }
      case 'kill': {
        const dx = kill.pos.x - T.x
        const dz = kill.pos.z - T.z
        const hl = Math.hypot(dx, dz) || 1
        const ux = dx / hl
        const uz = dz / hl
        const w = lerp(3.8, 3, u)
        want.set(T.x - ux * 2.4 - uz * s.flip * w, T.y + 0.7 + u * 0.5, T.z - uz * 2.4 + ux * s.flip * w)
        wantLook.set(T.x, T.y + 0.2, T.z).lerp(kill.pos, 0.55 + 0.45 * ease(u))
        fov = lerp(72, 58, ease(u))
        roll = s.flip * 0.05 * u
        break
      }
    }
  }

  const startPearl = (pr) => {
    const land = predictPearl(world, raycastBlocks, pr, voidY)
    const state = { id: pr.id, pr, land, t: 0 }
    if (land) {
      const dx = land.x - pr.pos.x
      const dz = land.z - pr.pos.z
      const dl = Math.hypot(dx, dz)
      const hx = dl > 0.5 ? dx / dl : head.x
      const hz = dl > 0.5 ? dz / dl : head.z
      const sg = sign()
      state.cam = new V(land.x - hz * sg * 6.5 - hx * 2.5, land.y + 1.7, land.z + hx * sg * 6.5 - hz * 2.5)
      want.copy(state.cam)
      clearFrom(land.x, land.y + 1.2, land.z)
      state.cam.copy(want)
    }
    pearlLook.set(pr.pos.x, pr.pos.y, pr.pos.z)
    return state
  }

  const writeOut = (speedH, fovBoost) => {
    const amp = 1 + Math.min(speedH, 14) * 0.04
    const n = (f, s) => Math.sin(clock * f + s) + 0.5 * Math.sin(clock * f * 2.3 + s * 1.7)
    out.pos = pos
    out.shakeX = n(1.7, 0) * 0.014 * amp + n(41, 0.5) * 0.05 * impact
    out.shakeY = n(2.1, 1.3) * 0.014 * amp + n(37, 1.1) * 0.05 * impact
    out.shakeZ = n(1.9, 2.6) * 0.014 * amp + n(43, 2.2) * 0.03 * impact
    out.rollShake = n(1.3, 5) * 0.004 + n(33, 3) * 0.012 * impact + rollKick
    out.fov = fovS + fovBoost - kick * 6
    out.roll = rollS
  }

  const updateDeath = (dt) => {
    dying.t += dt
    dying.vel.y = Math.max(-70, dying.vel.y - GRAVITY * dt)
    dying.pos.addScaledVector(dying.vel, dt)
    let transition = null
    if (!dying.started) {
      dying.started = true
      transition = 'cut'
      side.set(-head.z * dying.flip, 0, head.x * dying.flip)
      want.set(dying.pos.x + side.x * 4.2 - head.x * 1.5, dying.pos.y + 1.5, dying.pos.z + side.z * 4.2 - head.z * 1.5)
      clearFrom(dying.pos.x, dying.pos.y, dying.pos.z)
      pos.copy(want)
      look.copy(dying.pos)
    }
    look.lerp(dying.pos, damp(14, dt))
    const u = clamp01(dying.t / dying.dur)
    up.set(0, 1, 0)
    fovS = lerp(70, 54, ease(u))
    rollS = 0
    writeOut(0, 0)
    out.fade = ease(clamp01((dying.t - (dying.dur - 0.75)) / 0.5))
    out.body = dying.pos
    out.respawn = false
    out.transition = transition
    if (dying.t > dying.dur) dying.t = dying.dur
    return out
  }

  const update = (dt, p) => {
    dt = Math.min(dt, 0.1)
    clock += dt
    impact *= Math.exp(-7 * dt)
    kick *= Math.exp(-8 * dt)
    rollKick *= Math.exp(-5 * dt)
    if (p.dead) return dying ? updateDeath(dt) : null
    let respawn = false
    if (dying) {
      dying = null
      ready = false
      shot = null
      pearl = null
      kill = null
      fallT = 0
      respawn = true
    }
    chest.set(p.x, p.y + 1.0, p.z)
    if (!ready || chest.distanceTo(T) > 6) {
      T.copy(chest)
      last.copy(chest)
      vel.set(0, 0, 0)
    } else {
      T.lerp(chest, damp(16, dt))
      if (dt > 0) {
        tmp.copy(chest).sub(last).divideScalar(dt)
        vel.lerp(tmp, damp(6, dt))
      }
      last.copy(chest)
    }
    const hl = Math.hypot(p.dir.x, p.dir.z)
    if (hl > 1e-4) {
      if (!ready) head.set(p.dir.x / hl, 0, p.dir.z / hl)
      else {
        const k = damp(2.2, dt)
        head.x += (p.dir.x / hl - head.x) * k
        head.z += (p.dir.z / hl - head.z) * k
        const n = Math.hypot(head.x, head.z) || 1
        head.x /= n
        head.z /= n
      }
    }
    trackFoes(dt, p.foes)
    const speedH = Math.hypot(vel.x, vel.z)
    if (vel.y < -14) fallT += dt
    else fallT = Math.max(0, fallT - dt * 2)
    if (kill && shot?.type !== 'kill') {
      kill.age += dt
      if (kill.age > 1.5) kill = null
    }
    if (shot?.type === 'duel' && !foeNear && shot.t > 0.6) shot.t = shot.dur
    const hold = shot && impact > 0.3 && shot.t >= shot.dur && shot.t < shot.dur + 0.7
    let transition = null
    const mine = p.pearls[0]
    if (mine && (!pearl || pearl.id !== mine.id)) {
      pearl = startPearl(mine)
      shot = { type: 'pearl', t: 0, dur: 999 }
      transition = 'cut'
    } else if (pearl && !p.pearls.some((q) => q.id === pearl.id)) {
      pearl = null
      shot = { type: 'arrival', t: 0, dur: 1.9, dir: sign(), a0: Math.atan2(pos.z - T.z, pos.x - T.x) + 1.2 }
      transition = 'cut'
    } else if (kill && shot && shot.type !== 'pearl' && shot.type !== 'kill') {
      shot = { type: 'kill', t: 0, dur: KILL_DUR, flip: sign() }
      transition = 'cut'
    } else if (fallT > 0.25 && clock > fallCd && shot && shot.type !== 'pearl' && shot.type !== 'kill' && shot.type !== 'fall') {
      shot = { type: 'fall', t: 0, dur: 1.8, flip: sign() }
      fallCd = clock + 5
      transition = 'dissolve'
    } else if (!shot || (shot.t >= shot.dur && !hold)) {
      if (shot?.type === 'kill') kill = null
      shot = pickShot(speedH > 3, foeNear)
      transition = Math.random() < 0.4 ? 'dissolve' : 'cut'
    }
    if (!ready) transition = 'cut'
    shot.t += dt
    if (shot.type === 'pearl') {
      const pr = pearl.pr
      pearl.t += dt
      if (pearl.land) {
        const L = pearl.land
        const d = Math.hypot(pr.pos.x - L.x, pr.pos.y - L.y, pr.pos.z - L.z)
        const w = ease(clamp01(1 - d / 10)) * 0.7
        tmp.set(lerp(pr.pos.x, L.x, w), lerp(pr.pos.y, L.y, w), lerp(pr.pos.z, L.z, w))
        pearlLook.lerp(tmp, damp(12, dt))
        want.copy(pearl.cam)
        want.x += (L.x - pearl.cam.x) * 0.05 * pearl.t
        want.z += (L.z - pearl.cam.z) * 0.05 * pearl.t
        wantLook.copy(pearlLook)
        fov = lerp(66, 56, ease(clamp01(1 - d / 14)))
      } else {
        pearlLook.set(pr.pos.x, pr.pos.y, pr.pos.z)
        const sp = Math.hypot(pr.vel.x, pr.vel.y, pr.vel.z) || 1
        want.set(pr.pos.x - (pr.vel.x / sp) * 5, pr.pos.y + 1.2 - (pr.vel.y / sp) * 5, pr.pos.z - (pr.vel.z / sp) * 5)
        clearFrom(pr.pos.x, pr.pos.y, pr.pos.z)
        wantLook.copy(pearlLook)
        fov = 72
      }
      up.set(0, 1, 0)
      roll = 0
    } else {
      if (shot.type === 'kill') {
        kill.vel.y = Math.max(-60, kill.vel.y - GRAVITY * dt)
        kill.pos.addScaledVector(kill.vel, dt)
        if (kill.pos.y < voidY - 6 && shot.t > 1) shot.t = shot.dur
      }
      compute(shot)
      clearFrom(T.x, T.y, T.z)
    }
    if (transition || !ready) {
      pos.copy(want)
      look.copy(wantLook)
      fovS = fov
      rollS = roll
    } else {
      const kp = shot.type === 'pearl' ? 1 : damp(14, dt)
      pos.lerp(want, kp)
      look.lerp(wantLook, damp(shot.type === 'pearl' ? 30 : 12, dt))
      fovS += (fov - fovS) * damp(8, dt)
      rollS += (roll - rollS) * damp(6, dt)
    }
    ready = true
    const plain = shot.type === 'pearl' || shot.type === 'kill' || shot.type === 'arrival'
    writeOut(speedH, plain ? 0 : Math.min(speedH, 12) * 0.35)
    out.fade = 0
    out.body = null
    out.respawn = respawn
    out.transition = transition
    return out
  }

  return {
    update,
    reset,
    notify,
    get deathActive() { return !!dying && dying.t < dying.dur }
  }
}
