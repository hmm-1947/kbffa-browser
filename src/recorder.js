const DB_NAME = 'kbffa-recorder'
const STORE = 'kv'

const openDb = () => new Promise((resolve, reject) => {
  const req = indexedDB.open(DB_NAME, 1)
  req.onupgradeneeded = () => req.result.createObjectStore(STORE)
  req.onsuccess = () => resolve(req.result)
  req.onerror = () => reject(req.error)
})

const dbGet = async (key) => {
  try {
    const db = await openDb()
    return await new Promise((resolve) => {
      const req = db.transaction(STORE).objectStore(STORE).get(key)
      req.onsuccess = () => resolve(req.result)
      req.onerror = () => resolve(undefined)
    })
  } catch { return undefined }
}

const dbSet = async (key, value) => {
  try {
    const db = await openDb()
    await new Promise((resolve) => {
      const tx = db.transaction(STORE, 'readwrite')
      tx.objectStore(STORE).put(value, key)
      tx.oncomplete = resolve
      tx.onerror = resolve
    })
  } catch {}
}

const pickMime = () => {
  const list = ['video/webm;codecs=h264,opus', 'video/webm;codecs=vp8,opus', 'video/webm;codecs=vp9,opus', 'video/webm;codecs=vp8,opus', 'video/webm']
  return list.find((m) => window.MediaRecorder?.isTypeSupported?.(m)) || ''
}

const getFolder = async () => {
  if (!window.showDirectoryPicker) return null
  let dir = await dbGet('dir')
  if (dir) {
    try {
      let perm = await dir.queryPermission({ mode: 'readwrite' })
      if (perm !== 'granted') perm = await dir.requestPermission({ mode: 'readwrite' })
      if (perm === 'granted') return dir
    } catch {}
  }
  try {
    dir = await window.showDirectoryPicker({ id: 'kbffa-recordings', mode: 'readwrite', startIn: 'desktop' })
    await dbSet('dir', dir)
    return dir
  } catch { return null }
}

const OUTPUTS = [{ w: 1080, h: 1920, label: '1080p' }, { w: 720, h: 1280, label: '720p' }]
let outIdx = 1
try { outIdx = Math.min(OUTPUTS.length - 1, Math.max(0, Number(localStorage.getItem('kbffa-rec-out') ?? 1) | 0)) } catch {}
let SHORT_W = OUTPUTS[outIdx].w
let SHORT_H = OUTPUTS[outIdx].h
let frameMs = 1000 / 30
const DISSOLVE = 10
const FADE_IN = 14
const FADE_OUT = 12
export { SHORT_W, SHORT_H }

export function createRecorder(getAudioStream, canRecord = () => false) {
  let recorder = null
  let starting = false
  let chunks = []
  let writable = null
  let writing = Promise.resolve()
  let timer = 0
  let startedAt = 0
  let rec = null
  let ctx = null
  let tmp = null
  let tmpCtx = null
  let snap = null
  let snapCtx = null
  let vignette = null
  let pool = []
  let curW = SHORT_W
  let curH = SHORT_H
  let version = 0
  let lastFrame = 0
  let frames = 0
  let dissolve = 0
  let nextAt = 0
  let fadeInLeft = 0
  let fadeOutLeft = 0
  let stopping = false
  let caption = ''

  const badge = document.createElement('div')
  badge.style.cssText = 'position:fixed;top:10px;right:12px;z-index:99999;display:none;align-items:center;gap:8px;padding:5px 10px;background:rgba(0,0,0,.55);color:#fff;font:bold 14px monospace;border-radius:4px;pointer-events:none'
  const dot = document.createElement('span')
  dot.style.cssText = 'width:12px;height:12px;border-radius:50%;background:#ff2020;display:inline-block'
  const label = document.createElement('span')
  badge.append(dot, label)
  document.body.appendChild(badge)

  const tick = () => {
    const s = Math.floor((performance.now() - startedAt) / 1000)
    label.textContent = `REC ${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`
    dot.style.opacity = s % 2 ? '0.25' : '1'
  }

  const fileName = () => {
    const d = new Date()
    const p = (n) => String(n).padStart(2, '0')
    return `kbffa-short-${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}_${p(d.getHours())}-${p(d.getMinutes())}-${p(d.getSeconds())}.webm`
  }

  const download = (name, type) => {
    const blob = new Blob(chunks, { type: type || 'video/webm' })
    chunks = []
    const a = document.createElement('a')
    a.href = URL.createObjectURL(blob)
    a.download = name
    document.body.appendChild(a)
    a.click()
    a.remove()
    setTimeout(() => URL.revokeObjectURL(a.href), 60000)
  }

  const makeCanvas = () => {
    const c = document.createElement('canvas')
    c.width = SHORT_W
    c.height = SHORT_H
    return c
  }

  const buildPool = () => {
    version++
    tmp = document.createElement('canvas')
    tmp.width = curW
    tmp.height = curH
    tmpCtx = tmp.getContext('2d')
    pool = []
    for (let i = 0; i < 3; i++) {
      const buf = new Uint8Array(curW * curH * 4)
      pool.push({ buf, img: new ImageData(new Uint8ClampedArray(buf.buffer), curW, curH), v: version, w: curW, h: curH })
    }
  }

  const start = async () => {
    if (recorder || starting || !window.MediaRecorder || !canRecord()) return
    starting = true
    clearTimeout(toastTimer)
    dot.style.opacity = "1"
    const dir = await getFolder()
    const name = fileName()
    writable = null
    if (dir) {
      try { writable = await (await dir.getFileHandle(name, { create: true })).createWritable() } catch { writable = null }
    }
    rec = makeCanvas()
    ctx = rec.getContext('2d', { alpha: false, desynchronized: true })
    ctx.fillStyle = '#000'
    ctx.fillRect(0, 0, SHORT_W, SHORT_H)
    tmp = null
    snap = makeCanvas()
    snapCtx = snap.getContext('2d')
    vignette = makeCanvas()
    const vg = vignette.getContext('2d')
    const grad = vg.createRadialGradient(SHORT_W / 2, SHORT_H / 2, SHORT_H * 0.3, SHORT_W / 2, SHORT_H / 2, SHORT_H * 0.7)
    grad.addColorStop(0, 'rgba(0,0,0,0)')
    grad.addColorStop(0.6, 'rgba(0,0,0,0.08)')
    grad.addColorStop(1, 'rgba(0,0,0,0.5)')
    vg.fillStyle = grad
    vg.fillRect(0, 0, SHORT_W, SHORT_H)
    buildPool()
    frames = 0
    dissolve = 0
    lastFrame = 0
    nextAt = 0
    fadeInLeft = FADE_IN
    fadeOutLeft = 0
    stopping = false
    const stream = rec.captureStream(30)
    const audio = getAudioStream?.()
    if (audio) for (const t of audio.getAudioTracks()) stream.addTrack(t)
    const mimeType = pickMime()
    recorder = new MediaRecorder(stream, { ...(mimeType ? { mimeType } : {}), videoBitsPerSecond: SHORT_H >= 1920 ? 16000000 : 9000000, audioBitsPerSecond: 160000 })
    chunks = []
    writing = Promise.resolve()
    recorder.ondataavailable = (e) => {
      if (!e.data.size) return
      if (writable) {
        const w = writable
        writing = writing.then(() => w.write(e.data)).catch(() => {})
      } else chunks.push(e.data)
    }
    recorder.onstop = async () => {
      for (const t of stream.getTracks()) t.stop()
      if (writable) {
        await writing
        try { await writable.close() } catch {}
        writable = null
      } else download(name, mimeType)
      recorder = null
      stopping = false
      rec = ctx = tmp = tmpCtx = snap = snapCtx = vignette = null
      pool = []
    }
    recorder.start(1000)
    startedAt = performance.now()
    tick()
    timer = setInterval(tick, 500)
    badge.style.display = 'flex'
    starting = false
  }

  const finish = () => {
    if (!recorder || recorder.state === 'inactive') return
    clearInterval(timer)
    badge.style.display = 'none'
    recorder.stop()
  }

  const stop = () => {
    if (!recorder || stopping) return
    if (frames < 30) {
      finish()
      return
    }
    clearInterval(timer)
    badge.style.display = 'none'
    stopping = true
    fadeOutLeft = FADE_OUT
    setTimeout(finish, 1500)
  }

  const ready = () => !!recorder && !!ctx && pool.length > 0 && performance.now() >= nextAt - 1.5

  const smooth = (k) => k * k * (3 - 2 * k)

  const capture = (readFn, transition, fade = 0) => {
    if (!ready()) return false
    const now = performance.now()
    nextAt = nextAt === 0 || now - nextAt > frameMs * 3 ? now + frameMs : nextAt + frameMs
    lastFrame = now
    const slot = pool.pop()
    Promise.resolve(readFn(slot.buf)).then(() => {
      if (!ctx || slot.v !== version) return
      if (transition === 'dissolve') {
        snapCtx.drawImage(rec, 0, 0)
        dissolve = DISSOLVE - 1
      } else if (transition === 'cut') dissolve = 0
      tmpCtx.putImageData(slot.img, 0, 0)
      ctx.save()
      ctx.setTransform(1, 0, 0, -1, 0, SHORT_H)
      ctx.drawImage(tmp, 0, 0, slot.w, slot.h, 0, 0, SHORT_W, SHORT_H)
      ctx.restore()
      ctx.drawImage(vignette, 0, 0)
      if (caption && frames < 75) {
        ctx.save()
        ctx.font = `900 ${Math.round(SHORT_W * 0.085)}px Impact, sans-serif`
        ctx.textAlign = 'center'
        ctx.lineJoin = 'round'
        ctx.lineWidth = SHORT_W * 0.018
        ctx.strokeStyle = '#000'
        ctx.fillStyle = '#ffe14a'
        ctx.strokeText(caption, SHORT_W / 2, SHORT_H * 0.2)
        ctx.fillText(caption, SHORT_W / 2, SHORT_H * 0.2)
        ctx.restore()
      }
      if (dissolve > 0) {
        ctx.globalAlpha = smooth(dissolve / DISSOLVE)
        ctx.drawImage(snap, 0, 0)
        ctx.globalAlpha = 1
        dissolve--
      }
      let black = fade
      if (fadeInLeft > 0) {
        black = Math.max(black, smooth(fadeInLeft / FADE_IN))
        fadeInLeft--
      }
      if (fadeOutLeft > 0) {
        fadeOutLeft--
        black = Math.max(black, smooth(1 - fadeOutLeft / FADE_OUT))
      }
      if (black > 0.002) {
        ctx.fillStyle = `rgba(0,0,0,${Math.min(1, black)})`
        ctx.fillRect(0, 0, SHORT_W, SHORT_H)
      }
      frames++
      if (stopping && fadeOutLeft === 0) setTimeout(finish, 90)
    }).catch(() => {}).finally(() => { if (slot.v === version) pool.push(slot) })
    return true
  }

  let curScale = 1
  const setScale = (s) => {
    curScale = s
    const w = Math.round((SHORT_W * s) / 2) * 2
    const h = Math.round((SHORT_H * s) / 2) * 2
    if (w === curW) return
    curW = w
    curH = h
    if (recorder) buildPool()
  }

  const setFps = (f) => { frameMs = 1000 / f }

  let toastTimer = 0
  const cycleOutput = () => {
    if (recorder || starting) return
    outIdx = (outIdx + 1) % OUTPUTS.length
    SHORT_W = OUTPUTS[outIdx].w
    SHORT_H = OUTPUTS[outIdx].h
    try { localStorage.setItem('kbffa-rec-out', String(outIdx)) } catch {}
    setScale(curScale)
    label.textContent = 'Short quality: ' + OUTPUTS[outIdx].label
    dot.style.opacity = '0'
    badge.style.display = 'flex'
    clearTimeout(toastTimer)
    toastTimer = setTimeout(() => { if (!recorder) badge.style.display = 'none'; dot.style.opacity = '1' }, 1800)
  }

  return {
    toggle: () => (recorder ? stop() : start()),
    start,
    stop,
    ready,
    capture,
    setScale,
    setFps,
    cycleOutput,
    set caption(text) { caption = text },
    get frames() { return frames },
    get size() { return { w: curW, h: curH } },
    fadeIn: () => { fadeInLeft = 10 },
    get active() { return !!recorder }
  }
}
