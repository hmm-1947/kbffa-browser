export const PW = 0.6
export const PH = 1.8
const SWIMMING_HEIGHT = 0.6

export function lowPassage(world, pos) {
  const box = playerBox(pos)
  if (!overlapsSolid(world, box)) return false
  box.maxY = pos.y + SWIMMING_HEIGHT
  return !overlapsSolid(world, box)
}

export function playerBox(p, pad = 0) {
  const h = PW / 2 + pad
  return { minX: p.x - h, minY: p.y - pad, minZ: p.z - h, maxX: p.x + h, maxY: p.y + PH + pad, maxZ: p.z + h }
}

export function overlapsSolid(world, b) {
  const boxes = world.collectBoxes(Math.floor(b.minX), Math.ceil(b.maxX) - 1, Math.floor(b.minY), Math.ceil(b.maxY) - 1, Math.floor(b.minZ), Math.ceil(b.maxZ) - 1)
  for (const c of boxes) {
    if (b.maxX > c[0] && b.minX < c[3] && b.maxY > c[1] && b.minY < c[4] && b.maxZ > c[2] && b.minZ < c[5]) return true
  }
  return false
}

const off = (b, x, y, z) => ({
  minX: b.minX + x,
  minY: b.minY + y,
  minZ: b.minZ + z,
  maxX: b.maxX + x,
  maxY: b.maxY + y,
  maxZ: b.maxZ + z
})

const reduce = (v, s) => (v > -s && v < s ? 0 : v > 0 ? v - s : v + s)

export const STEP_HEIGHT = 0.6

function collect(world, b, dx, dy, dz, descending) {
  return world.collectBoxes(
    Math.floor(b.minX + Math.min(dx, 0)),
    Math.ceil(b.maxX + Math.max(dx, 0)) - 1,
    Math.floor(b.minY + Math.min(dy, 0)),
    Math.ceil(b.maxY + Math.max(dy, 0)) - 1,
    Math.floor(b.minZ + Math.min(dz, 0)),
    Math.ceil(b.maxZ + Math.max(dz, 0)) - 1,
    b.minY,
    descending
  )
}

function sweep(boxes, b, dx, dy, dz) {
  for (const c of boxes) {
    if (b.maxX <= c[0] || b.minX >= c[3] || b.maxZ <= c[2] || b.minZ >= c[5]) continue
    if (dy > 0 && b.maxY <= c[1]) dy = Math.min(dy, c[1] - b.maxY)
    else if (dy < 0 && b.minY >= c[4]) dy = Math.max(dy, c[4] - b.minY)
  }
  b.minY += dy
  b.maxY += dy
  for (const c of boxes) {
    if (b.maxY <= c[1] || b.minY >= c[4] || b.maxZ <= c[2] || b.minZ >= c[5]) continue
    if (dx > 0 && b.maxX <= c[0]) dx = Math.min(dx, c[0] - b.maxX)
    else if (dx < 0 && b.minX >= c[3]) dx = Math.max(dx, c[3] - b.minX)
  }
  b.minX += dx
  b.maxX += dx
  for (const c of boxes) {
    if (b.maxY <= c[1] || b.minY >= c[4] || b.maxX <= c[0] || b.minX >= c[3]) continue
    if (dz > 0 && b.maxZ <= c[2]) dz = Math.min(dz, c[2] - b.maxZ)
    else if (dz < 0 && b.minZ >= c[5]) dz = Math.max(dz, c[5] - b.minZ)
  }
  b.minZ += dz
  b.maxZ += dz
  return [dx, dy, dz]
}

export function moveEntity(world, e, dx, dy, dz) {
  const p = e.pos
  const box = playerBox(p)
  if (e.swimming) box.maxY = p.y + SWIMMING_HEIGHT
  if (e.sneaking && e.onGround) {
    const s = 0.05
    while (dx !== 0 && !overlapsSolid(world, off(box, dx, -1, 0))) dx = reduce(dx, s)
    while (dz !== 0 && !overlapsSolid(world, off(box, 0, -1, dz))) dz = reduce(dz, s)
    while (dx !== 0 && dz !== 0 && !overlapsSolid(world, off(box, dx, -1, dz))) {
      dx = reduce(dx, s)
      dz = reduce(dz, s)
    }
  }
  const ox = dx
  const oy = dy
  const oz = dz
  const wasGround = e.onGround
  const start = { ...box }
  const [dx1, dy1, dz1] = sweep(collect(world, box, dx, dy, dz, e.sneaking), box, dx, dy, dz)
  let rx = dx1
  let ry = dy1
  let rz = dz1
  let ground = oy !== dy1 && oy < 0
  let hit = ox !== dx1 || oz !== dz1
  if (!e.swimming && world.shapes && hit && (wasGround || ground) && (ox !== 0 || oz !== 0)) {
    const b2 = { ...start }
    const sb = collect(world, start, ox, STEP_HEIGHT, oz, e.sneaking)
    const up = sweep(sb, b2, 0, STEP_HEIGHT, 0)[1]
    const [dx2, , dz2] = sweep(sb, b2, ox, 0, oz)
    sweep(sb, b2, 0, -up, 0)
    if (dx2 * dx2 + dz2 * dz2 > dx1 * dx1 + dz1 * dz1 + 1e-9 && b2.minY >= start.minY - 1e-9) {
      Object.assign(box, b2)
      rx = dx2
      rz = dz2
      ry = oy < 0 ? 0 : oy
      ground = oy <= 0
      hit = ox !== dx2 || oz !== dz2
    }
  }
  p.x = (box.minX + box.maxX) / 2
  p.y = box.minY
  p.z = (box.minZ + box.maxZ) / 2
  e.onGround = ground
  e.hCollide = hit
  if (ox !== rx) e.vel.x = 0
  if (oy !== ry) e.vel.y = 0
  if (oz !== rz) e.vel.z = 0
}
