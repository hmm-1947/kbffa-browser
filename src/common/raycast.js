export function raycastBlocks(world, ox, oy, oz, dx, dy, dz, maxDist, includeNonSolid = false) {
  const hittable = (x, y, z) => includeNonSolid ? world.get(x, y, z) !== 0 : world.isSolid(x, y, z)
  let x = Math.floor(ox)
  let y = Math.floor(oy)
  let z = Math.floor(oz)
  const sx = dx > 0 ? 1 : -1
  const sy = dy > 0 ? 1 : -1
  const sz = dz > 0 ? 1 : -1
  const tdx = dx !== 0 ? Math.abs(1 / dx) : Infinity
  const tdy = dy !== 0 ? Math.abs(1 / dy) : Infinity
  const tdz = dz !== 0 ? Math.abs(1 / dz) : Infinity
  let tx = dx > 0 ? (x + 1 - ox) * tdx : dx < 0 ? (ox - x) * tdx : Infinity
  let ty = dy > 0 ? (y + 1 - oy) * tdy : dy < 0 ? (oy - y) * tdy : Infinity
  let tz = dz > 0 ? (z + 1 - oz) * tdz : dz < 0 ? (oz - z) * tdz : Infinity
  let nx = 0
  let ny = 0
  let nz = 0
  let t = 0
  if (hittable(x, y, z)) return { x, y, z, nx, ny, nz, t: 0 }
  if (!Number.isFinite(dx) || !Number.isFinite(dy) || !Number.isFinite(dz)) return null
  // Bound iterations defensively so a pathological input can never hang
  // the caller: one step per unit of maxDist is always enough headroom.
  let guard = Math.ceil(maxDist) * 3 + 8
  for (;;) {
    if (--guard < 0) return null
    if (tx <= ty && tx <= tz) {
      t = tx
      if (t > maxDist) return null
      x += sx
      tx += tdx
      nx = -sx
      ny = 0
      nz = 0
    } else if (ty <= tz) {
      t = ty
      if (t > maxDist) return null
      y += sy
      ty += tdy
      nx = 0
      ny = -sy
      nz = 0
    } else {
      t = tz
      if (t > maxDist) return null
      z += sz
      tz += tdz
      nx = 0
      ny = 0
      nz = -sz
    }
    if (hittable(x, y, z)) return { x, y, z, nx, ny, nz, t }
  }
}

export function raycastOutline(world, o, d, maxDist, boxesOf) {
  const cell = o.map(Math.floor)
  const step = d.map((v) => (v > 0 ? 1 : -1))
  const delta = d.map((v) => (v ? Math.abs(1 / v) : Infinity))
  const next = d.map((v, i) => (v ? (v > 0 ? cell[i] + 1 - o[i] : o[i] - cell[i]) * delta[i] : Infinity))
  let t = 0
  while (t <= maxDist) {
    const id = world.get(...cell)
    if (id) {
      const boxes = boxesOf(world, id)
      const hit = boxes.some((b) => {
        let near = 0
        let far = maxDist
        for (let i = 0; i < 3; i++) {
          const a = (cell[i] + b[i] - o[i]) / (d[i] || 1e-9)
          const c = (cell[i] + b[i + 3] - o[i]) / (d[i] || 1e-9)
          near = Math.max(near, Math.min(a, c))
          far = Math.min(far, Math.max(a, c))
        }
        return near <= far
      })
      if (hit) return { x: cell[0], y: cell[1], z: cell[2], id, boxes }
    }
    const i = next[0] <= next[1] && next[0] <= next[2] ? 0 : next[1] <= next[2] ? 1 : 2
    t = next[i]
    cell[i] += step[i]
    next[i] += delta[i]
  }
  return null
}

export function shapeEdges(boxes) {
  const axes = [0, 1, 2].map((a) => [...new Set(boxes.flatMap((b) => [b[a], b[a + 3]]))].sort((x, y) => x - y))
  const filled = (p) => boxes.some((b) => p.every((v, i) => v > b[i] && v < b[i + 3]))
  const out = []
  for (let a = 0; a < 3; a++) {
    const u = (a + 1) % 3
    const v = (a + 2) % 3
    for (let i = 0; i + 1 < axes[a].length; i++) {
      for (const pu of axes[u]) {
        for (const pv of axes[v]) {
          const q = [[-1, -1], [1, -1], [-1, 1], [1, 1]].map(([du, dv]) => {
            const p = []
            p[a] = (axes[a][i] + axes[a][i + 1]) / 2
            p[u] = pu + du * 1e-4
            p[v] = pv + dv * 1e-4
            return filled(p)
          })
          const n = q.filter(Boolean).length
          if (n === 1 || n === 3 || (n === 2 && q[0] === q[3])) {
            for (const end of [axes[a][i], axes[a][i + 1]]) {
              const p = []
              p[a] = end
              p[u] = pu
              p[v] = pv
              out.push(...p.map((c) => (c - 0.5) * 1.004))
            }
          }
        }
      }
    }
  }
  return out
}

export function rayBox(ox, oy, oz, dx, dy, dz, b, maxT) {
  let tmin = 0
  let tmax = maxT
  const o = [ox, oy, oz]
  const d = [dx, dy, dz]
  const lo = [b.minX, b.minY, b.minZ]
  const hi = [b.maxX, b.maxY, b.maxZ]
  for (let i = 0; i < 3; i++) {
    if (Math.abs(d[i]) < 1e-9) {
      if (o[i] < lo[i] || o[i] > hi[i]) return null
      continue
    }
    let t1 = (lo[i] - o[i]) / d[i]
    let t2 = (hi[i] - o[i]) / d[i]
    if (t1 > t2) {
      const s = t1
      t1 = t2
      t2 = s
    }
    if (t1 > tmin) tmin = t1
    if (t2 < tmax) tmax = t2
    if (tmin > tmax) return null
  }
  return tmin
}
