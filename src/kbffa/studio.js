import { raycastBlocks } from '../common/raycast.js'
import { predictPearl, createDirector } from './director.js'
import { CONFIG as C } from '../common/config.js'

const NAMES = ['Blaze', 'Nova', 'Viper', 'Echo', 'Frost', 'Rogue', 'Onyx', 'Pixel']
const SLOT = { stick: 0, bow: 1, pearl: 3, plate: 4, feather: 5 }
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const hex = (s) => [...s].map((c) => c.charCodeAt(0).toString(16)).join('').padEnd(32, '0').slice(0, 32)
const flat = (a, b) => Math.hypot(a.x - b.x, a.z - b.z)
const yawTo = (a, b) => Math.atan2(-(b.x - a.x), b.z - a.z)
const pitchTo = (a, b) => -Math.atan2(b.y - a.y, flat(a, b))

export function start(api) {
  const { world, game, recorder } = api
  const bots = []
  let subject = null
  let tally = null
  const status = document.createElement('div')
  status.style.cssText = 'position:fixed;left:10px;top:10px;z-index:100000;background:#000c;color:#fff;font:14px monospace;padding:6px 10px'
  document.body.appendChild(status)
  const say = (t) => { status.textContent = t; console.log('[studio] ' + t) }

  // Recolour the default skin so every bot reads as a different player.
  const skinFor = async (i) => {
    const img = new Image()
    img.src = '/textures/entity/steve.png'
    await img.decode()
    const cv = document.createElement('canvas')
    cv.width = cv.height = 64
    const g = cv.getContext('2d', { willReadFrequently: true })
    g.drawImage(img, 0, 0)
    const data = g.getImageData(0, 0, 64, 64)
    const shirt = [[230, 50, 50], [240, 150, 30], [240, 220, 40], [60, 200, 70], [40, 200, 230], [60, 80, 230], [160, 60, 220], [240, 90, 180]][i % 8]
    const d = data.data
    for (let k = 0; k < d.length; k += 4) {
      const [r, gr, b] = [d[k], d[k + 1], d[k + 2]]
      const teal = gr > r * 1.6 && b > r * 1.4
      const jeans = b > r * 1.25 && b > gr * 1.25
      if (!teal && !jeans) continue
      const l = Math.max(r, gr, b) / (teal ? 170 : 260)
      for (let n = 0; n < 3; n++) d[k + n] = Math.min(255, shirt[n] * l)
    }
    let s = ''
    for (let k = 0; k < d.length; k += 8192) s += String.fromCharCode(...d.subarray(k, k + 8192))
    return btoa(s)
  }

  const connect = (name) => new Promise((resolve, reject) => {
    const ws = new WebSocket('ws://' + location.host + '/ws')
    const bot = { name, ws, id: null, me: null, all: [], seq: 0, brain: null, once: {}, yaw: 0, pitch: 0 }
    bot.chat = (text) => ws.send(JSON.stringify({ type: 'chat', text }))
    ws.onopen = () => ws.send(JSON.stringify({ type: 'join', server: 'kbffa', name, guestStats: hex('st' + name) }))
    ws.onerror = reject
    ws.onmessage = ({ data }) => {
      const m = JSON.parse(data)
      if (m.type === 'error') reject(new Error(m.message))
      if (m.type === 'joined') {
        bot.id = m.playerId
        skinFor(NAMES.indexOf(name)).then((pixels) => { ws.send(JSON.stringify({ type: 'set_skin', pixels })); resolve(bot) })
      }
      if (m.type !== 'snapshot') return
      bot.all = m.players
      bot.mapSeconds = m.mapSeconds
      bot.mapRevision = m.mapRevision
      if (name === NAMES[0]) for (const e of m.events || []) if (tally && ['launch', 'teleport', 'melee_hit', 'arrow_hit', 'death', 'plate_place', 'pearl_throw'].includes(e.type || e.kind)) tally[e.type || e.kind] = (tally[e.type || e.kind] || 0) + 1
      bot.me = m.players.find((p) => p.id === bot.id)
      if (!bot.me) return
      const inp = (bot.me.alive && bot.brain?.(bot)) || {}
      // The server keeps only 4 queued inputs, so repeat one-shot actions to survive bursts.
      if (bot.once.useClick) {
        Object.assign(inp, bot.once)
        if (++bot.sent >= 6) bot.once = {}
      } else bot.sent = 0
      if (inp.yaw !== undefined) bot.yaw = inp.yaw
      if (inp.pitch !== undefined) bot.pitch = inp.pitch
      ws.send(JSON.stringify({ type: 'input', mapRevision: m.mapRevision, seq: ++bot.seq, fwd: 0, strafe: 0, slot: 0, ...inp, yaw: bot.yaw, pitch: bot.pitch }))
    }
  })

  const ground = (x, z) => {
    const h = raycastBlocks(world, x + 0.5, 158, z + 0.5, 0, -1, 0, 200)
    return h ? h.y + 1 : null
  }

  const findArena = (spawnY) => {
    let best = null
    for (let x = -70; x <= 70; x += 3) {
      for (let z = -70; z <= 70; z += 3) {
        const d = Math.hypot(x, z)
        const y = ground(x, z)
        if (d < 14 || y === null || y > spawnY + 12) continue
        let good = 0
        let total = 0
        for (let i = -7; i <= 7; i++) {
          for (let k = -7; k <= 7; k++) {
            if (i * i + k * k > 49) continue
            total++
            const h = ground(x + i, z + k)
            if (h !== null && Math.abs(h - y) <= 1) good++
          }
        }
        let wide = 0
        for (let i = -16; i <= 16; i += 4) {
          for (let k = -16; k <= 16; k += 4) {
            const h = ground(x + i, z + k)
            if (h !== null && Math.abs(h - y) <= 3) wide++
          }
        }
        const score = good / total + wide / 81 - d * 0.001
        if (!best || score > best.score) best = { x: x + 0.5, y, z: z + 0.5, score }
      }
    }
    return best
  }

  const nearest = (c, dx, dz) => {
    for (let k = 1; k >= 0; k -= 0.1) {
      const x = Math.floor(c.x + dx * k)
      const z = Math.floor(c.z + dz * k)
      const y = ground(x, z)
      if (y !== null && Math.abs(y - c.y) <= 2) return { x: x + 0.5, y, z: z + 0.5 }
    }
    return { ...c }
  }

  // Creative flight to a mark, then back to survival.
  const goTo = (bot, goal, cruise) => new Promise((resolve) => {
    let tick = 0
    let arrived = false
    const done = () => { bot.brain = null; resolve() }
    bot.brain = () => {
      const me = bot.me
      const p = me.pos
      const creative = !!me.creativeSlots
      tick++
      if (tick > 700) return done()
      if (arrived) {
        if (!creative) return done()
        if (tick % 20 === 0) bot.chat('/gamemode survival')
        return {}
      }
      if (!creative) {
        if (tick % 20 === 1) bot.chat('/gamemode creative')
        return {}
      }
      const d = flat(p, goal)
      if (d < 0.7 && me.onGround) { arrived = true; return {} }
      if (!me.sim.flying) return Math.random() < 0.07 ? { toggleFlight: true } : {}
      const high = d > 1.5
      return {
        yaw: d > 0.3 ? yawTo(p, goal) : bot.yaw,
        pitch: 0,
        fwd: Math.min(1, d / 6),
        jump: high && p.y < cruise,
        sneak: !high || p.y > cruise + 2
      }
    }
  })

  const fight = (bot, targetOf, opt = {}) => {
    let t = Math.floor(Math.random() * 8)
    bot.brain = () => {
      const o = targetOf()
      const me = bot.me
      if (!o?.me?.alive) return {}
      const d = flat(me.pos, o.me.pos)
      t++
      const yaw = yawTo(me.pos, o.me.pos)
      return {
        yaw,
        pitch: pitchTo(me.pos, o.me.pos),
        fwd: d > (opt.keep ?? 1.8) ? 1 : 0,
        strafe: d < 4 ? (Math.floor(t / 14) % 2 ? 0.7 : -0.7) : 0,
        sprint: true,
        jump: d > 5 && me.onGround,
        slot: opt.slot ?? (Math.floor(t / (opt.every ?? 12)) % 5 === 4 ? SLOT.stick : 6),
        attack: d < 3 && t % (opt.every ?? 12) === 0
      }
    }
  }

  const run = (bot, pointOf, slot = SLOT.stick) => {
    bot.brain = () => {
      const g = pointOf()
      const d = flat(bot.me.pos, g)
      return { yaw: d > 0.5 ? yawTo(bot.me.pos, g) : bot.yaw, pitch: 0, fwd: d > 0.8 ? 1 : 0, sprint: true, slot }
    }
  }

  const feather = (bot) => { bot.once = { slot: SLOT.feather, useClick: true } }

  const throwPearl = (bot, goal) => {
    const eye = { x: bot.me.pos.x, y: bot.me.pos.y + 1.52, z: bot.me.pos.z }
    const yaw = yawTo(eye, goal)
    let best = null
    for (let pitch = -1.2; pitch <= 0.9; pitch += 0.02) {
      const cp = Math.cos(pitch)
      const vel = { x: -Math.sin(yaw) * cp * 1.5, y: -Math.sin(pitch) * 1.5, z: Math.cos(yaw) * cp * 1.5 }
      const hit = predictPearl(world, raycastBlocks, { pos: eye, vel }, C.VOID_Y)
      if (!hit) continue
      const err = Math.hypot(hit.x - goal.x, hit.y - goal.y, hit.z - goal.z) + Math.abs(pitch + 0.35) * 0.6
      if (!best || err < best.err) best = { err, pitch }
    }
    if (best) bot.once = { slot: SLOT.pearl, yaw, pitch: best.pitch, useClick: true }
  }

  const dropPlate = (bot, yaw) => { bot.once = { slot: SLOT.plate, yaw, pitch: 0.75, useClick: true, fwd: 0 } }

  const bow = (bot, target, ticks = 22) => {
    let t = 0
    bot.brain = () => {
      const o = target.me
      const p = bot.me.pos
      const d = flat(p, o.pos)
      const lead = d / 2.7
      const aim = { x: o.pos.x + o.vel.x * lead, y: o.pos.y + o.vel.y * lead * 0.4 + 0.025 * lead * lead, z: o.pos.z + o.vel.z * lead }
      t++
      return { slot: SLOT.bow, yaw: yawTo(p, aim), pitch: pitchTo(p, aim), useHeld: t % (ticks + 3) < ticks }
    }
  }

  const around = (c, n, r, a0 = 0) => Array.from({ length: n }, (_, i) => nearest(c, Math.cos(a0 + i * 6.283 / n) * r, Math.sin(a0 + i * 6.283 / n) * r))

  const SCENES = [
    {
      id: 'pearl-trap', title: 'PEARL TRAP', secs: 13, cast: 4,
      marks: (c) => [nearest(c, -6, 0), nearest(c, 14, 10), nearest(c, 14, -10), nearest(c, 2, 15)],
      cues: (b, c) => [
        [0, () => { subject = b[0]; run(b[0], () => nearest(c, 5, 0)) }],
        [1.4, () => { subject = b[1]; throwPearl(b[1], nearest(c, 8, 2)) }],
        [2.2, () => throwPearl(b[2], nearest(c, 3, -5))],
        [2.8, () => { throwPearl(b[3], nearest(c, 0, 5)); fight(b[1], () => b[0]) }],
        [4, () => { subject = b[0]; fight(b[2], () => b[0]); fight(b[3], () => b[0]); fight(b[0], () => b[1], { every: 18 }) }],
        [9, () => { throwPearl(b[0], nearest(c, -9, -4)) }],
        [10.6, () => { subject = b[2]; throwPearl(b[2], b[0].me.pos); fight(b[0], () => b[2]) }]
      ]
    },
    {
      id: 'jump-pad-trap', title: 'JUMP PAD TRAP', secs: 12, cast: 3,
      marks: (c) => [nearest(c, -8, 0), nearest(c, 1, 0), nearest(c, 2, 7)],
      cues: (b, c) => [
        [0, () => { subject = b[1]; b[1].brain = () => ({ yaw: Math.PI / 2, pitch: 0.75, slot: SLOT.plate }) }],
        [0.8, () => { dropPlate(b[1], Math.PI / 2) }],
        [1.8, () => { subject = b[0]; run(b[1], () => nearest(c, 6, 0)); run(b[0], () => nearest(c, 6, 0)) }],
        [2.6, () => { bow(b[2], b[0]); bow(b[1], b[0], 16) }],
        [6.5, () => { subject = b[2]; fight(b[1], () => b[0]); fight(b[2], () => b[0]); fight(b[0], () => b[1]) }]
      ]
    },
    {
      id: 'speed-hunt', title: 'SPEED HUNT', secs: 13, cast: 5,
      marks: (c) => [nearest(c, -5, 0), nearest(c, -10, 3), nearest(c, -10, -3), nearest(c, -9, 7), nearest(c, -9, -7)],
      cues: (b, c) => [
        [0, () => { subject = b[1]; b.forEach((x) => { x.brain = null; feather(x) }) }],
        [0.6, () => {
          let k = 0
          const route = around(c, 6, 6, 0)
          run(b[0], () => { if (flat(b[0].me.pos, route[k]) < 1.6) k = (k + 1) % 6; return route[k] }, SLOT.feather)
          b.slice(1).forEach((x) => fight(x, () => b[0]))
        }],
        [3.5, () => { subject = b[0] }],
        [7, () => { fight(b[0], () => b[1]); subject = b[2] }],
        [10, () => { subject = b[0] }]
      ]
    },
    {
      id: 'ffa-chaos', title: '8 PLAYER CHAOS', secs: 15, cast: 8,
      marks: (c) => around(c, 8, 7),
      cues: (b, c) => [
        [0, () => { subject = b[0]; b.forEach((x, i) => fight(x, () => b[i ^ 1])) }],
        [0.5, () => { feather(b[0]); feather(b[3]) }],
        [1, () => fight(b[0], () => b[1])],
        [3.5, () => { subject = b[4]; throwPearl(b[4], nearest(c, -3, 3)) }],
        [5, () => { b.forEach((x, i) => fight(x, () => b[(i + 3) % 8])) }],
        [6.5, () => { bow(b[6], b[1]) }],
        [8, () => { subject = b[2]; throwPearl(b[2], nearest(c, 4, -4)) }],
        [9.5, () => { b.forEach((x, i) => fight(x, () => b[(i + 5) % 8])) }],
        [12, () => { subject = b[5] }]
      ]
    }
  ]

  // What the director should follow; main.js asks once per rendered frame.
  let floor = 0
  let center = { x: 0, z: 0 }
  let fallSince = 0
  const view = () => {
    if (!subject) return null
    // Do not film empty sky: after a short fall shot, cut to someone still on the island.
    const away = subject.me && (subject.me.pos.y < floor - 7 || Math.hypot(subject.me.pos.x - center.x, subject.me.pos.z - center.z) > 24)
    if (away) {
      fallSince ||= performance.now()
      if (performance.now() - fallSince > 500) {
        const next = bots.find((b) => b !== subject && b.brain && b.me?.alive && b.me.pos.y >= floor - 3 && Math.hypot(b.me.pos.x - center.x, b.me.pos.z - center.z) <= 20)
        if (next) { subject = next; fallSince = 0; api.resetDirector() }
      }
    } else fallSince = 0
    const q = game.players.get(subject.id)
    if (!q) return null
    const foes = []
    for (const p of game.players.values()) {
      if (p.id !== q.id && p.alive && !p.spectator) foes.push({ id: p.id, x: p.pos.x, y: p.pos.y, z: p.pos.z })
    }
    return {
      id: q.id, x: q.pos.x, y: q.pos.y, z: q.pos.z,
      dir: q.look(),
      pearls: game.pearls.filter((pr) => Number(pr.owner) === subject.id),
      foes, dead: false
    }
  }

  const shoot = async (only) => {
    say('joining world')
    await api.join()
    await sleep(6000)
    if (!api.isAdmin()) throw new Error('recording is for admins only')
    api.send({ type: 'chat', text: '/gamemode spectator' })
    for (const n of NAMES) if (!bots.some((b) => b.name === n)) bots.push(await connect(n))
    await sleep(2500)
    if (!bots.every((b) => game.players.has(b.id))) throw new Error('camera is not connected to the server')
    // The first MediaRecorder take of a session comes out empty, so burn one.
    subject = bots[0]
    recorder.caption = ''
    await recorder.start()
    await sleep(2500)
    recorder.stop()
    await sleep(2500)
    for (const scene of SCENES) {
      if (only && !only.includes(scene.id)) continue
      subject = null
      if (bots[0].mapSeconds < scene.secs + 60) {
        say('waiting ' + bots[0].mapSeconds + 's for the map to rotate')
        const was = bots[0].mapRevision
        while (bots[0].mapRevision === was) await sleep(1000)
        await sleep(8000)
      }
      say('setting up ' + scene.id)
      api.send({ type: 'chat', text: '/gamemode spectator' })
      await Promise.all(bots.filter((b) => b.me.creativeSlots).map((b) => { b.chat('/gamemode survival'); return sleep(500) }))
      const c = findArena(101)
      floor = c.y
      center = c
      say('arena at ' + [c.x, c.y, c.z].join(' ') + ' score ' + c.score.toFixed(2) + ' map ' + bots[0].mapRevision + ' left ' + bots[0].mapSeconds)
      const cast = bots.slice(0, scene.cast)
      const marks = scene.marks(c)
      const extra = bots.slice(scene.cast)
      await Promise.all([
        ...cast.map((b, i) => goTo(b, marks[i], c.y + 14)),
        ...extra.map((b, i) => goTo(b, nearest(c, (i - 3) * 4, -22), c.y + 14))
      ])
      for (const b of cast) { bots[0].chat('/give enderpearl ' + b.name + ' 8'); await sleep(150) }
      for (let tries = 0; tries < 2; tries++) {
        await Promise.all(cast.map((b, i) => flat(b.me.pos, marks[i]) > 3 || Math.abs(b.me.pos.y - marks[i].y) > 3 ? goTo(b, marks[i], c.y + 14) : null))
      }
      await sleep(1000)
      subject = cast[0]
      api.resetDirector()
      recorder.caption = scene.title
      say('ready ' + cast.map((b) => Math.round(Math.hypot(b.me.pos.x - c.x, b.me.pos.z - c.z)) + '/' + Math.round(b.me.pos.y - c.y)).join(' ') + ' seen ' + cast.filter((b) => game.players.has(b.id)).length + ' spectator ' + api.local.spectator)
      tally = {}
      say('recording ' + scene.id)
      status.style.display = 'none'
      await recorder.start()
      const t0 = performance.now()
      for (const [at, cue] of scene.cues(cast, c)) {
        await sleep(Math.max(0, at * 1000 - (performance.now() - t0)))
        cue()
      }
      await sleep(Math.max(0, scene.secs * 1000 - (performance.now() - t0)))
      recorder.stop()
      await sleep(3000)
      status.style.display = ''
      for (const b of bots) b.brain = null
      say('events ' + JSON.stringify(tally) + ' frames ' + recorder.frames)
      say('saved ' + scene.id)
    }
    subject = null
    say('done')
    window.__studio.done = true
  }

  window.__studio = { view, shoot, done: false, bots }
  const go = document.createElement('button')
  go.textContent = 'ACTION: record all shorts'
  go.style.cssText = 'position:fixed;left:10px;bottom:10px;z-index:100000;font:bold 18px monospace;padding:12px 18px;cursor:pointer'
  go.onclick = () => { go.remove(); shoot().catch((e) => say('error: ' + e.message)) }
  document.body.appendChild(go)
}
