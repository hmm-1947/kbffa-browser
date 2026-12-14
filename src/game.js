import { CONFIG as C, inAdZone } from './config.js'
import { World, SCAFFOLDING } from './world.js'
import { BLOCK_DEFS, ID } from './blocks.js'
import { moveEntity, playerBox, overlapsSolid } from './physics.js'
import { raycastBlocks, rayBox } from './raycast.js'

const gauss = () =>
  (Math.random() + Math.random() + Math.random() + Math.random() + Math.random() + Math.random() - 3) * 1.414

export class Player {
  constructor(id, name, isBot) {
    this.id = id
    this.name = name
    this.isBot = isBot
    this.pos = { x: 0, y: 0, z: 0 }
    this.prev = { x: 0, y: 0, z: 0 }
    this.vel = { x: 0, y: 0, z: 0 }
    this.yaw = 0
    this.pitch = 0
    this.prevYaw = 0
    this.prevPitch = 0
    this.onGround = false
    this.hCollide = false
    this.sprinting = false
    this.wantSprint = false
    this.sneaking = false
    this.input = { fwd: 0, strafe: 0, jump: false, sneak: false, swim: false }
    this.act = { attack: false, breakHeld: false, useHeld: false, sprintTap: false }
    this.slot = 0
    this.jumpTicks = 0
    this.fallDistance = 0
    this.stepDistance = 0
    this.hurtTime = 0
    this.hurtAnim = 0
    this.kills = 0
    this.deaths = 0
    this.killStreak = 0
    this.deathStreak = 0
    this.stats = null
    this.coins = 0
    this.pearls = C.START_PEARLS
    this.arrows = C.START_ARROWS
    this.plate = null
    this.bowTicks = -1
    this.useDelay = 0
    this.breakDelay = 0
    this.swingTick = -100
    this.lastAttacker = null
    this.lastAttackTime = -1000
    this.alive = true
    this.ping = 0
    this.pingAt = null
    this.respawnAt = 0
    this.queue = []
    this.inputAck = 0
    this.starved = 0
    this.placeSeq = 0
    this.placeAck = 0
    this.effects = []
  }

  effect(name) {
    const e = this.effects.find((x) => x[0] === name)
    return e ? e[2] : null
  }

  eye() {
    return { x: this.pos.x, y: this.pos.y + (this.minecart ? 1.2 : this.sneaking ? 1.54 : 1.62), z: this.pos.z }
  }

  look() {
    const cp = Math.cos(this.pitch)
    return { x: -Math.sin(this.yaw) * cp, y: -Math.sin(this.pitch), z: Math.cos(this.yaw) * cp }
  }
}

export class Game {
  constructor(map) {
    this.map = map
    this.world = new World(C.WORLD)
    map.build(this.world)
    this.updateSpawnPlatform()
    this.players = new Map()
    this.arrows = []
    this.pearls = []
    this.plates = []
    this.placed = new Map()
    this.time = 0
    this.events = []
    this.nextId = 1
    this.nextEntityId = 1
    this.botsEnabled = true
    this.queuedInput = false
  }

  addPlayer(name, isBot = false, id = this.nextId) {
    this.nextId = Math.max(this.nextId, id + 1)
    const p = new Player(id, name, isBot)
    this.players.set(p.id, p)
    this.respawn(p)
    return p
  }

  removePlayer(id) {
    this.players.delete(id)
  }

  setSlot(p, n) {
    p.slot = n
    p.bowTicks = -1
    p.act.usePending = false
    p.pendingTarget = null
  }

  respawn(p) {
    p.effects = []
    const s = this.map.spawn
    p.pos.x = s.x + (Math.random() - 0.5) * 1.6
    p.pos.y = s.y
    p.pos.z = s.z + (Math.random() - 0.5) * 1.6
    Object.assign(p.prev, p.pos)
    p.vel.x = p.vel.y = p.vel.z = 0
    p.yaw = Math.atan2(p.pos.x, -p.pos.z)
    p.pitch = 0
    p.prevYaw = p.yaw
    p.prevPitch = 0
    p.alive = true
    p.onGround = false
    p.hurtTime = 0
    p.hurtAnim = 0
    p.pearls = C.START_PEARLS
    p.arrows = C.START_ARROWS
    p.bowTicks = -1
    p.wantSprint = false
    p.sprinting = false
    p.fallDistance = 0
    p.stepDistance = 0
    p.lastAttacker = null
    p.slot = 0
    this.events.push({ type: 'respawn', id: p.id })
  }

  update() {
    this.time++
    for (const p of this.players.values()) {
      if (!p.alive) {
        if (p.queue.length) {
          p.inputAck = p.queue[p.queue.length - 1].seq
          p.queue.length = 0
        }
        if (this.time >= p.respawnAt) this.respawn(p)
        continue
      }
      Object.assign(p.prev, p.pos)
      p.prevYaw = p.yaw
      if (this.queuedInput && !p.isBot) {
        let n = p.queue.length > 4 ? 2 : 1
        let stepped = false
        while (n-- > 0 && p.queue.length && p.alive) {
          stepped = true
          this.applyInput(p, p.queue.shift())
          this.actions(p)
          this.move(p)
          if (p.pos.y < C.VOID_Y) this.kill(p)
        }
        if (stepped) p.starved = 0
        else if (p.alive && (++p.starved >= 3 || p.hurtTime > C.HURT_RESISTANT / 2)) {
          p.input.fwd = 0
          p.input.strafe = 0
          p.input.jump = false
          this.move(p)
          if (p.pos.y < C.VOID_Y) this.kill(p)
        }
        continue
      }
      if (p.isBot) this.think(p)
      this.actions(p)
      this.move(p)
      if (p.pos.y < C.VOID_Y) this.kill(p)
    }
    this.updatePlates()
    this.updateArrows()
    this.updatePearls()
    this.expire()
  }

  applyInput(p, r) {
    const i = p.input
    i.fwd = r.fwd
    i.strafe = r.strafe
    i.jump = r.jump
    i.sneak = r.sneak
    p.yaw = r.yaw
    p.pitch = r.pitch
    if (r.slot !== p.slot) this.setSlot(p, r.slot)
    if (r.stopSprint) p.wantSprint = false
    if (r.sprint) p.act.sprintTap = true
    if (r.attack) p.act.attack = true
    p.actionTarget = r.target
    if (r.useClick) {
      p.act.usePending = true
      p.pendingTarget = r.target
    }
    p.act.useHeld = r.useHeld
    p.placeSeq = r.placeSeq
    p.inputAck = r.seq
  }

  think(p) {
    p.input.fwd = 0
    p.input.strafe = 0
    p.input.jump = false
    p.input.sneak = false
    if (!this.botsEnabled) return
    let t = null
    let best = 1e9
    for (const q of this.players.values()) {
      // Bots only ever go after real players, never each other.
      if (q === p || !q.alive || q.isBot) continue
      const d = Math.hypot(q.pos.x - p.pos.x, q.pos.z - p.pos.z)
      if (d < best) {
        best = d
        t = q
      }
    }
    if (!t) return
    p.slot = 0
    p.yaw = Math.atan2(-(t.pos.x - p.pos.x), t.pos.z - p.pos.z)
    p.pitch = -Math.atan2(t.pos.y + 0.9 - (p.pos.y + 1.62), Math.max(best, 0.01))
    if (best > 1.2) p.input.fwd = 1
    if (best > 3.5 && !p.wantSprint) p.act.sprintTap = true
    p.input.strafe = Math.sin(this.time / 12 + p.id) > 0.3 ? 1 : 0
    p.input.jump = p.onGround && this.time % 23 === p.id % 23
    if (best < 3 && this.time % 9 === 0) p.act.attack = true
  }

  actions(p) {
    const a = p.act
    if (p.useDelay > 0) p.useDelay--
    if (a.attack) {
      a.attack = false
      p.swingTick = this.time
      const t = this.pickPlayer(p)
      if (t) this.melee(p, t)
    }
    // Attacking is exclusively for combat in KBFFA. Blocks, including player
    // placements, are never breakable.
    a.breakHeld = false
    const slot = C.HOTBAR[p.slot]
    const type = slot && slot.type
    if (type === 'bow') {
      if (a.useHeld && (p.bowTicks >= 0 || p.arrows > 0)) p.bowTicks = p.bowTicks < 0 ? 0 : p.bowTicks + 1
      else if (p.bowTicks >= 0) {
        this.shoot(p)
        p.bowTicks = -1
      }
    } else {
      p.bowTicks = -1
      let waiting = (a.useHeld || a.usePending) && p.useDelay > 0
      if ((a.useHeld || a.usePending) && p.useDelay === 0) {
        const clicked = a.usePending
        if (clicked && p.pendingTarget) p.actionTarget = p.pendingTarget
        a.usePending = false
        p.pendingTarget = null
        if (type === 'block') {
          p.useDelay = 4
          waiting = false
          p.placeAck = p.placeSeq
          if (this.placeBlock(p)) p.swingTick = this.time
        } else if (type === 'pearl') {
          p.useDelay = 4
          this.throwPearl(p)
        } else if (type === 'feather' && clicked && p.effect('speed') === null) {
          p.effects.push(['speed', 15 * 20, 1])
        } else if (type === 'plate') {
          p.useDelay = 4
          this.placePlate(p)
        }
      }
      if (type !== 'block' || !waiting) p.placeAck = p.placeSeq
    }
  }

  move(p, trackFalls = true, drawingBow = p.bowTicks >= 0) {
    if (p.minecart) return
    const startedOnGround = p.onGround
    const inp = p.input
    const v = p.vel
    p.sneaking = inp.sneak
    if (p.hurtTime > 0) p.hurtTime--
    if (p.hurtAnim > 0) p.hurtAnim--
    if (p.spectator) {
      const speed = 0.55 * 1.25 ** ((p.spectatorSpeed ?? 4) - 4) / Math.max(1, Math.hypot(inp.fwd, inp.strafe))
      const forward = inp.fwd * Math.cos(p.pitch)
      v.x = (inp.strafe * Math.cos(p.yaw) - forward * Math.sin(p.yaw)) * speed
      v.z = (forward * Math.cos(p.yaw) + inp.strafe * Math.sin(p.yaw)) * speed
      v.y = (Number(inp.jump) - Number(inp.sneak) - inp.fwd * Math.sin(p.pitch)) * speed
      const w = this.world
      p.pos.x = Math.max(-w.ox - 64, Math.min(w.sx - w.ox + 64, p.pos.x + v.x))
      p.pos.y = Math.max(-8, Math.min(w.sy + 64, p.pos.y + v.y))
      p.pos.z = Math.max(-w.oz - 64, Math.min(w.sz - w.oz + 64, p.pos.z + v.z))
      p.onGround = p.sneaking = p.sprinting = false
      return
    }
    if (p.creative && p.flying) {
      const w = this.world
      if (p.act.sprintTap && inp.fwd > 0) p.wantSprint = true
      if (inp.fwd <= 0) p.wantSprint = false
      p.act.sprintTap = false
      const speed = (p.wantSprint ? 1.05 : 0.55) / Math.max(1, Math.hypot(inp.fwd, inp.strafe))
      const sin = Math.sin(p.yaw)
      const cos = Math.cos(p.yaw)
      p.sneaking = false
      p.sprinting = p.wantSprint
      p.onGround = false
      const horizontalDrag = inp.fwd || inp.strafe ? 0.6 : 0.78
      v.x = v.x * horizontalDrag + (inp.strafe * cos - inp.fwd * sin) * speed * 0.4
      v.y = v.y * 0.6 + (Number(inp.jump) - Number(inp.sneak)) * 0.35 * 0.4
      v.z = v.z * horizontalDrag + (inp.fwd * cos + inp.strafe * sin) * speed * 0.4
      moveEntity(w, p, v.x, v.y, v.z)
      p.pos.x = Math.max(-w.ox - 16, Math.min(w.sx - w.ox + 16, p.pos.x))
      p.pos.z = Math.max(-w.oz - 16, Math.min(w.sz - w.oz + 16, p.pos.z))
      p.pos.y = Math.max(-8, Math.min(w.sy + 64, p.pos.y))
      if (p.onGround && inp.sneak) p.flying = false
      return
    }
    if (p.act.sprintTap && inp.fwd > 0 && !p.sneaking) p.wantSprint = true
    p.act.sprintTap = false
    if (inp.fwd <= 0 || p.sneaking || drawingBow) p.wantSprint = false
    if (p.wantSprint && p.hCollide) p.wantSprint = false
    p.sprinting = p.wantSprint
    if (Math.abs(v.x) < 0.005) v.x = 0
    if (Math.abs(v.y) < 0.005) v.y = 0
    if (Math.abs(v.z) < 0.005) v.z = 0
    if (p.jumpTicks > 0) p.jumpTicks--
    for (const e of p.effects) e[1]--
    p.effects = p.effects.filter((e) => e[1] > 0)
    const w = this.world
    const bx = Math.floor(p.pos.x)
    const bz = Math.floor(p.pos.z)
    const flFeet = w.flagsAt(bx, Math.floor(p.pos.y + 0.1), bz)
    const flBody = w.flagsAt(bx, Math.floor(p.pos.y + 0.9), bz)
    const flBelow = w.flagsAt(bx, Math.floor(p.pos.y - 0.5), bz)
    const fluid = w.fluidFlags(p.pos)
    const inWater = (fluid & 2) !== 0
    const inLava = (fluid & 4) !== 0
    const swimming = this.map?.parkour && inWater && !inLava && inp.swim && !p.creative
    if (inWater) p.sneaking = false
    const scaffolding = (w.flagsAt(bx, Math.floor(p.pos.y), bz) & SCAFFOLDING) !== 0
    const climbing = scaffolding || ((flFeet | flBody) & 1) !== 0
    const inWeb = ((flFeet | flBody) & 256) !== 0
    const levitation = p.effect('levitation')
    let slip = 1
    if (p.onGround) slip = flBelow & 64 ? 0.989 : flBelow & 32 ? 0.98 : flBelow & 8 ? 0.8 : 0.6
    const speed = p.effect('speed')
    const featherEquipped = !this.map?.parkour && C.HOTBAR[p.slot]?.type === 'feather'
    const speedMultiplier = Math.max(featherEquipped ? 1.4 : 1, speed === null ? 1 : 1 + 0.2 * (speed + 1)) * (featherEquipped && speed !== null ? 1.15 : 1)
    const jumpBoost = p.effect('jump_boost') !== null ? 0.1 * (p.effect('jump_boost') + 1) : 0
    if (inp.jump) {
      if (inWater || inLava) v.y += 0.04
      else if (p.onGround && p.jumpTicks === 0) {
        v.y = C.JUMP_VY + jumpBoost
        this.events.push({ type: 'jump', id: p.id, block: this.world.get(Math.floor(p.pos.x), Math.floor(p.pos.y - 0.01), Math.floor(p.pos.z)) })
        if (!this.map?.parkour && !p.sneaking && speedMultiplier > 1) {
          const momentum = Math.hypot(v.x, v.z)
          if (momentum > 0) {
            const launch = 1 + Math.min(speedMultiplier - 1, 0.10 / momentum)
            v.x *= launch
            v.z *= launch
          }
        }
        if (p.sprinting) {
          v.x -= Math.sin(p.yaw) * 0.2
          v.z += Math.cos(p.yaw) * 0.2
        }
        p.jumpTicks = 10
      }
    } else p.jumpTicks = 0
    let strafe = inp.strafe * 0.98
    let fwd = inp.fwd * 0.98
    if (inWater && inp.sneak) v.y -= 0.05
    if (swimming) {
      v.y -= Math.sin(p.pitch) * fwd * 0.06
      fwd *= Math.cos(p.pitch)
    }
    if (p.sneaking) {
      strafe *= 0.3
      fwd *= 0.3
    }
    if (drawingBow) {
      strafe *= 0.2
      fwd *= 0.2
    }
    const coasting = p.creative && !inp.fwd && !inp.strafe
    const f4 = p.onGround ? Math.max(slip * 0.91, coasting ? 0.75 : 0) : 0.91
    let base = 0.1 * (p.sprinting ? 1.3 : 1)
    base *= speedMultiplier
    if (p.effect('slowness') !== null) base *= Math.max(0, 1 - 0.15 * (p.effect('slowness') + 1))
    const accel = swimming ? 0.045 : inWater ? 0.025 : inLava ? 0.02 : p.onGround ? (base * 0.16277136) / (f4 * f4 * f4) : p.sprinting ? 0.026 : 0.02
    let d = strafe * strafe + fwd * fwd
    if (d >= 1e-4) {
      d = Math.sqrt(d)
      if (d < 1) d = 1
      d = accel / d
      strafe *= d
      fwd *= d
      const sin = Math.sin(p.yaw)
      const cos = Math.cos(p.yaw)
      v.x += strafe * cos - fwd * sin
      v.z += fwd * cos + strafe * sin
    }
    if (climbing) {
      v.x = Math.max(-0.15, Math.min(0.15, v.x))
      v.z = Math.max(-0.15, Math.min(0.15, v.z))
      if (v.y < -0.15) v.y = -0.15
      if (p.sneaking && !scaffolding && v.y < 0) v.y = 0
      if (p.hCollide || inp.jump) v.y = 0.2
    }
    if (inWeb) {
      v.x *= 0.25
      v.y *= 0.05
      v.z *= 0.25
    }
    const startY = p.pos.y
    const vy0 = v.y
    moveEntity(this.world, p, v.x, v.y, v.z)
    const landedInFluid = w.fluidFlags(p.pos) & 6
    if (vy0 < 0 && v.y === 0 && !p.sneaking && w.flagsAt(bx, Math.floor(p.pos.y - 0.2), bz) & 8) {
      v.y = -vy0
      p.onGround = false
    }
    if (inWeb) {
      v.x = 0
      v.y = 0
      v.z = 0
    }
    const landed = !startedOnGround && p.onGround && vy0 < 0
    let landingSound = 'step'
    if (trackFalls) {
      if (inWater || inLava || landedInFluid || inWeb || climbing || levitation !== null || p.effect('slow_falling') !== null || (vy0 < 0 && v.y > 0)) p.fallDistance = 0
      else p.fallDistance += Math.max(0, startY - p.pos.y)
      if (p.onGround) {
        const power = Math.floor(p.fallDistance + 1e-6 - 3)
        if (power > 0) landingSound = power > 4 ? 'fall_big' : 'fall_small'
        p.fallDistance = 0
      }
    }
    const walked = Math.hypot(p.pos.x - p.prev.x, p.pos.z - p.prev.z)
    if (landed && !inWater && !inLava && !landedInFluid) {
      p.stepDistance = 0
      this.events.push({ type: landingSound, id: p.id, block: w.get(Math.floor(p.pos.x), Math.floor(p.pos.y - 0.01), Math.floor(p.pos.z)) })
    } else if (startedOnGround && p.onGround && walked > 0) {
      p.stepDistance += walked
      if (p.stepDistance >= 1.65) {
        p.stepDistance %= 1.65
        this.events.push({ type: 'step', id: p.id, block: this.world.get(Math.floor(p.pos.x), Math.floor(p.pos.y - 0.01), Math.floor(p.pos.z)) })
      }
    }
    if (flBelow & 144 && p.onGround) {
      v.x *= 0.4
      v.z *= 0.4
    }
    if (inWater || inLava) {
      const k = inLava ? 0.5 : swimming ? 0.88 : 0.8
      v.x *= k
      v.y = v.y * k - (swimming ? 0.004 : 0.02)
      v.z *= k
      if (inWater && (fluid & 2048)) v.y = Math.max(v.y - 0.03, -0.3)
      else if (inWater && (fluid & 1024)) v.y = Math.min(v.y + 0.06, 0.7)
      if (p.hCollide && (inLava || inp.jump || (swimming && inp.fwd > 0))) {
        const b = playerBox({ x: p.pos.x + v.x, y: p.pos.y + 0.6, z: p.pos.z + v.z })
        if (!overlapsSolid(this.world, b)) v.y = 0.3
      }
    } else if (levitation !== null) {
      v.y += (0.05 * (levitation + 1) - v.y) * 0.2
      v.x *= f4
      v.z *= f4
    } else {
      const gravity = !p.parkour && v.y <= 0 && p.effect('slow_falling') !== null ? 0.01 : 0.08
      v.y = (v.y - gravity) * 0.98
      v.x *= f4
      v.z *= f4
    }
  }

  pickPlayer(p) {
    const e = p.eye()
    const d = p.look()
    const bh = raycastBlocks(this.world, e.x, e.y, e.z, d.x, d.y, d.z, C.REACH_ATTACK)
    let bt = bh ? bh.t : C.REACH_ATTACK
    let best = null
    for (const q of this.players.values()) {
      if (q === p || !q.alive) continue
      const t = rayBox(e.x, e.y, e.z, d.x, d.y, d.z, playerBox(q.pos, 0.1), bt)
      if (t !== null && t <= bt) {
        best = q
        bt = t
      }
    }
    return best
  }

  hit(v, a) {
    if (this.inSpawnCombatZone(v.pos) || this.inSpawnCombatZone(a.pos)) return false
    if (v.hurtTime > C.HURT_RESISTANT / 2) return false
    v.hurtTime = C.HURT_RESISTANT
    v.hurtAnim = 10
    v.lastAttacker = a.id
    v.lastAttackTime = this.time
    let dx = a.pos.x - v.pos.x
    let dz = a.pos.z - v.pos.z
    while (dx * dx + dz * dz < 1e-4) {
      dx = (Math.random() - 0.5) * 0.02
      dz = (Math.random() - 0.5) * 0.02
    }
    const f = Math.hypot(dx, dz)
    v.vel.x = v.vel.x / 2 - (dx / f) * 0.4
    v.vel.y = v.vel.y / 2 + 0.4
    v.vel.z = v.vel.z / 2 - (dz / f) * 0.4
    if (v.vel.y > 0.4) v.vel.y = 0.4
    this.events.push({ type: 'hurt', id: v.id, angle: (Math.atan2(dz, dx) * 180) / Math.PI })
    return true
  }

  melee(p, t) {
    if (!this.hit(t, p)) return
    this.events.push({ type: 'melee_hit', id: p.id })
    const kb = (p.slot === 0 ? C.KB_LEVEL : 0) + (p.sprinting ? 1 : 0)
    if (kb > 0) {
      t.vel.x += -Math.sin(p.yaw) * kb * 0.5
      t.vel.y += 0.1
      t.vel.z += Math.cos(p.yaw) * kb * 0.5
      p.vel.x *= 0.6
      p.vel.z *= 0.6
      p.wantSprint = false
      p.sprinting = false
    }
  }

  target(p) {
    // The client's reported actionTarget is only a hint for which face was
    // clicked; it must match an authoritative raycast from the player's own
    // eye/look, never trusted on distance alone. A distance-only check let a
    // client claim any in-range block regardless of line of sight, which is
    // how blocks ended up placed somewhere other than where the player was
    // actually looking, and let placements happen through walls.
    const e = p.eye()
    const d = p.look()
    const hit = raycastBlocks(this.world, e.x, e.y, e.z, d.x, d.y, d.z, C.REACH_BLOCK)
    const claimed = p.actionTarget
    p.actionTarget = null
    if (!claimed) return hit
    const nx = claimed.nx | 0
    const ny = claimed.ny | 0
    const nz = claimed.nz | 0
    if (Math.abs(nx) + Math.abs(ny) + Math.abs(nz) !== 1) return hit
    if (hit && hit.x === claimed.x && hit.y === claimed.y && hit.z === claimed.z) return { ...hit, nx, ny, nz }
    if (!this.world.isSolid(claimed.x, claimed.y, claimed.z)) return hit
    const cx = claimed.x + 0.5 - e.x
    const cy = claimed.y + 0.5 - e.y
    const cz = claimed.z + 0.5 - e.z
    const dist = Math.hypot(cx, cy, cz)
    if (dist > C.REACH_BLOCK + 1.0) return hit
    const los = raycastBlocks(this.world, e.x, e.y, e.z, cx / dist, cy / dist, cz / dist, dist + 0.5)
    if (!los || los.x !== claimed.x || los.y !== claimed.y || los.z !== claimed.z) return hit
    return { x: claimed.x, y: claimed.y, z: claimed.z, nx, ny, nz, t: dist }
  }

  breakBlock(p) {
    return false
  }

  canPlace(x, y, z) {
    if (!this.world.inBounds(x, y, z) || y > C.BUILD_MAX_Y || inAdZone(x, y, z) || this.world.get(x, y, z) !== 0) return false
    if (this.plates.some((pl) => pl.x === x && pl.y === y && pl.z === z)) return false
    for (const q of this.players.values()) {
      if (!q.alive) continue
      const b = playerBox(q.pos)
      if (b.minX < x + 1 && b.maxX > x && b.minY < y + 1 && b.maxY > y && b.minZ < z + 1 && b.maxZ > z) return false
    }
    return true
  }

  placeBlock(p) {
    const h = this.target(p)
    if (!h) return false
    const x = h.x + h.nx
    const y = h.y + h.ny
    const z = h.z + h.nz
    if (!this.canPlace(x, y, z) || this.inSpawnBuildZone(x, y, z)) return false
    this.world.set(x, y, z, ID[C.PLACE_BLOCK])
    this.placed.set(`${x},${y},${z}`, this.time + C.BLOCK_LIFETIME)
    if (p.stats) p.stats.blocksPlaced++
    this.events.push({ type: 'block_place', id: p.id, sound: BLOCK_DEFS[ID[C.PLACE_BLOCK]]?.sound || 'stone' })
    return true
  }

  placePlate(p) {
    if (p.plate) {
      this.events.push({ type: 'plate_cd', id: p.id })
      return
    }
    const h = this.target(p)
    if (!h || h.ny !== 1) return
    const x = h.x
    const y = h.y + 1
    const z = h.z
    if (inAdZone(x, y, z) || this.inSpawnBuildZone(x, y, z) || this.world.get(x, y, z) !== 0 || this.plates.some((pl) => pl.x === x && pl.y === y && pl.z === z)) return
    const pl = { id: this.nextEntityId++, x, y, z, owner: p.id, expire: this.time + C.PLATE_LIFETIME }
    this.plates.push(pl)
    p.plate = pl
    p.swingTick = this.time
    this.events.push({ type: 'plate_place', id: p.id })
  }

  updatePlates() {
    for (let i = this.plates.length - 1; i >= 0; i--) {
      const pl = this.plates[i]
      if (this.time >= pl.expire || !this.world.isSolid(pl.x, pl.y - 1, pl.z)) {
        this.plates.splice(i, 1)
        const o = this.players.get(pl.owner)
        if (o && o.plate === pl) o.plate = null
        continue
      }
      for (const q of this.players.values()) {
        if (!q.alive) continue
        const b = playerBox(q.pos)
        if (
          b.minX < pl.x + 0.875 &&
          b.maxX > pl.x + 0.125 &&
          b.minZ < pl.z + 0.875 &&
          b.maxZ > pl.z + 0.125 &&
          b.minY < pl.y + 0.25 &&
          b.maxY > pl.y
        ) {
          q.vel.y = C.PLATE_LAUNCH_VY
          q.onGround = false
          this.events.push({ type: 'launch', id: q.id })
        }
      }
    }
  }

  shoot(p) {
    let f = p.bowTicks / 20
    f = (f * f + f * 2) / 3
    if (f < 0.1) return
    if (f > 1) f = 1
    if (!C.INFINITE_ARROWS) {
      if (p.arrows <= 0) return
      p.arrows--
    }
    const d = p.look()
    const e = p.eye()
    const sp = f * 3
    const pos = { x: e.x - Math.cos(p.yaw) * 0.16, y: e.y - 0.1, z: e.z - Math.sin(p.yaw) * 0.16 }
    const vel = {
      x: (d.x + gauss() * 0.0075) * sp,
      y: (d.y + gauss() * 0.0075) * sp,
      z: (d.z + gauss() * 0.0075) * sp
    }
    this.arrows.push({
      id: this.nextEntityId++,
      pos,
      prev: { ...pos },
      vel,
      dir: { x: d.x, y: d.y, z: d.z },
      owner: p.id,
      age: 0,
      stuck: false,
      stuckTicks: 0
    })
    this.events.push({ type: 'bow_shoot', id: p.id, power: f })
    p.swingTick = this.time
  }

  throwPearl(p) {
    if (p.pearls <= 0) return
    p.pearls--
    const d = p.look()
    const e = p.eye()
    const pos = { x: e.x - Math.cos(p.yaw) * 0.16, y: e.y - 0.1, z: e.z - Math.sin(p.yaw) * 0.16 }
    const vel = {
      x: (d.x + gauss() * 0.0075) * 1.5,
      y: (d.y + gauss() * 0.0075) * 1.5,
      z: (d.z + gauss() * 0.0075) * 1.5
    }
    this.pearls.push({ id: this.nextEntityId++, pos, prev: { ...pos }, vel, owner: p.id, age: 0 })
    if (p.stats) p.stats.pearlsThrown++
    this.events.push({ type: 'pearl_throw', id: p.id })
    p.swingTick = this.time
  }

  sweep(pr, sp, dx, dy, dz) {
    const bh = raycastBlocks(this.world, pr.pos.x, pr.pos.y, pr.pos.z, dx, dy, dz, sp)
    let bt = bh ? bh.t : sp
    let who = null
    for (const q of this.players.values()) {
      if (!q.alive || (q.id === pr.owner && pr.age < 5)) continue
      const t = rayBox(pr.pos.x, pr.pos.y, pr.pos.z, dx, dy, dz, playerBox(q.pos, 0.3), bt)
      if (t !== null && t <= bt) {
        who = q
        bt = t
      }
    }
    return { bh, bt, who }
  }

  updateArrows() {
    for (let i = this.arrows.length - 1; i >= 0; i--) {
      const a = this.arrows[i]
      Object.assign(a.prev, a.pos)
      if (a.stuck) {
        if (++a.stuckTicks > C.ARROW_STAY_TICKS) this.arrows.splice(i, 1)
        continue
      }
      a.age++
      const sp = Math.hypot(a.vel.x, a.vel.y, a.vel.z)
      if (sp < 1e-6) {
        a.stuck = true
        a.vel = { x: 0, y: 0, z: 0 }
        continue
      }
      const dx = a.vel.x / sp
      const dy = a.vel.y / sp
      const dz = a.vel.z / sp
      a.dir = { x: dx, y: dy, z: dz }
      const { bh, bt, who } = this.sweep(a, sp, dx, dy, dz)
      if (who) {
        const o = this.players.get(a.owner)
        if (o && this.hit(who, o) && who !== o) this.events.push({ type: 'arrow_hit_player', id: a.owner })
        this.arrows.splice(i, 1)
        continue
      }
      if (bh) {
        a.pos.x += dx * bt
        a.pos.y += dy * bt
        a.pos.z += dz * bt
        a.stuck = true
        a.vel = { x: 0, y: 0, z: 0 }
        this.events.push({ type: 'arrow_hit', id: a.owner })
        continue
      }
      a.pos.x += a.vel.x
      a.pos.y += a.vel.y
      a.pos.z += a.vel.z
      a.vel.x *= 0.99
      a.vel.y = a.vel.y * 0.99 - 0.05
      a.vel.z *= 0.99
      if (a.pos.y < C.VOID_Y - 30) this.arrows.splice(i, 1)
    }
  }

  updatePearls() {
    for (let i = this.pearls.length - 1; i >= 0; i--) {
      const pr = this.pearls[i]
      Object.assign(pr.prev, pr.pos)
      pr.age++
      const sp = Math.hypot(pr.vel.x, pr.vel.y, pr.vel.z)
      if (sp < 1e-6) {
        this.pearls.splice(i, 1)
        continue
      }
      const dx = pr.vel.x / sp
      const dy = pr.vel.y / sp
      const dz = pr.vel.z / sp
      const { bh, bt, who } = this.sweep(pr, sp, dx, dy, dz)
      if (who || bh) {
        const o = this.players.get(pr.owner)
        const pt = { x: pr.pos.x + dx * bt, y: pr.pos.y + dy * bt, z: pr.pos.z + dz * bt }
        if (who && o && who !== o) this.hit(who, o)
        if (o && o.alive) this.teleport(o, pt, who ? null : { x: bh.nx, y: bh.ny, z: bh.nz })
        this.pearls.splice(i, 1)
        continue
      }
      pr.pos.x += pr.vel.x
      pr.pos.y += pr.vel.y
      pr.pos.z += pr.vel.z
      pr.vel.x *= 0.99
      pr.vel.y = pr.vel.y * 0.99 - 0.03
      pr.vel.z *= 0.99
      if (pr.pos.y < C.VOID_Y - 40 || pr.age > 300) this.pearls.splice(i, 1)
    }
  }

  teleport(o, pt, n) {
    let { x, y, z } = pt
    if (n) {
      if (Math.abs(n.y) < 0.5) {
        x += n.x * 0.31
        z += n.z * 0.31
      } else if (n.y < 0) y -= 1.8
    }
    o.fallDistance = 0
    o.pos.x = x
    o.pos.y = y
    o.pos.z = z
    for (let k = 0; k < 80 && overlapsSolid(this.world, playerBox(o.pos)); k++) o.pos.y += 0.1
    Object.assign(o.prev, o.pos)
    this.events.push({ type: 'teleport', id: o.id })
  }

  kill(p) {
    let killer = null
    if (p.lastAttacker !== null && this.time - p.lastAttackTime <= C.KILL_CREDIT_TICKS) {
      killer = this.players.get(p.lastAttacker) || null
    }
    if (killer === p) killer = null
    if (killer) {
      killer.kills++
      killer.coins++
      killer.killStreak++
      killer.deathStreak = 0
      killer.pearls += C.PEARL_PER_KILL
    }
    p.deaths++
    p.killStreak = 0
    p.deathStreak++
    p.alive = false
    p.respawnAt = this.time + C.RESPAWN_TICKS
    p.bowTicks = -1
    this.events.push({ type: 'death', victim: p.id, killer: killer ? killer.id : null, victimName: p.name, killerName: killer ? killer.name : null })
  }

  updateSpawnPlatform() {
    this.spawnPlatform = new Set()
    if (this.map.parkour) return
    const spawn = this.map.spawn
    const floor = Math.floor(spawn.y) - 1
    const pending = [[Math.floor(spawn.x), Math.floor(spawn.z)]]
    while (pending.length) {
      const [x, z] = pending.pop()
      const key = `${x},${z}`
      if (!this.world.isSolid(x, floor, z) || this.spawnPlatform.has(key)) continue
      this.spawnPlatform.add(key)
      pending.push([x - 1, z], [x + 1, z], [x, z - 1], [x, z + 1])
    }
  }

  inSpawnBuildZone(x, y, z) {
    const height = this.map.spawn.y
    return this.inSpawnCombatZone({ x: x + 0.5, y, z: z + 0.5 })
      || (y >= height - 1 && y <= height + 4 && this.spawnPlatform.has(`${x},${z}`))
  }

  inSpawnCombatZone(pos) {
    if (this.map.parkour) return false
    const s = this.map.spawn
    const x = Math.floor(Math.abs(pos.x - s.x) + 0.2)
    const z = Math.floor(Math.abs(pos.z - s.z) + 0.2)
    return Math.max(x, z) <= 5 && x + z <= 7 && pos.y >= s.y - 1 && pos.y <= s.y + 4
  }

  expire() {
    for (const [k, t] of this.placed) {
      if (this.time >= t) {
        const [x, y, z] = k.split(',').map(Number)
        this.world.set(x, y, z, 0)
        this.placed.delete(k)
      }
    }
  }

  nextBotName() {
    const taken = new Set([...this.players.values()].map((q) => q.name.toLowerCase()))
    let n = 1
    while (taken.has(`bot${n}`)) n++
    return `Bot${n}`
  }

  command(text, pid) {
    const msg = String(text).trim().replace(/\u00a7/g, '')
    if (!msg) return
    if (msg[0] !== '/') {
      const who = this.players.get(pid)
      this.events.push({ type: 'chat', text: `<${who ? who.name : 'Player'}> ${msg}` })
      return
    }
    const parts = msg.split(/\s+/)
    const cmd = (parts[0] || '').toLowerCase()
    if (cmd === '/bot') {
      const arg = (parts[1] || '').toLowerCase()
      if (arg === 'on') {
        // /bot on [count]: spawn melee-only bots (default 3, max 10). They chase
        // and hit real players with their stick; no bow, pearls, blocks or plates.
        const want = Math.max(1, Math.min(10, parseInt(parts[2], 10) || 3))
        this.botsEnabled = true
        const bots = [...this.players.values()].filter((q) => q.isBot)
        for (let i = bots.length; i < want; i++) this.addPlayer(this.nextBotName(), true)
        for (let i = bots.length - 1; i >= want; i--) this.removePlayer(bots[i].id)
        this.events.push({ type: 'chat', text: `Bots: ON (${want})` })
      } else if (arg === 'off') {
        this.botsEnabled = false
        for (const [id, q] of [...this.players]) if (q.isBot) this.players.delete(id)
        this.events.push({ type: 'chat', text: 'Bots: OFF' })
      } else {
        this.events.push({ type: 'chat', text: 'Usage: /bot on [count] | /bot off' })
      }
      return
    }
    this.events.push({ type: 'chat', text: '\u00a7cUnknown or incomplete command, see below for error' })
    this.events.push({ type: 'chat', text: `\u00a7c\u00a7n${msg.slice(1)}\u00a7r\u00a7c\u00a7o<--[HERE]` })
  }
}
