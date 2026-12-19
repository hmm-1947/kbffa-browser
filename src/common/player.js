import { CONFIG as C } from './config.js'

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
    this.swimming = false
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

  eyeHeight() {
    return this.minecart || this.horse ? 1.2 : this.swimming ? 0.4 : this.sneaking ? 1.54 : 1.62
  }

  eye() {
    return { x: this.pos.x, y: this.pos.y + this.eyeHeight(), z: this.pos.z }
  }

  look() {
    const cp = Math.cos(this.pitch)
    return { x: -Math.sin(this.yaw) * cp, y: -Math.sin(this.pitch), z: Math.cos(this.yaw) * cp }
  }
}
