export const SCAFFOLDING = 8192
export const SCAFFOLDING_BOTTOM = 16384

export class World {
  constructor(c) {
    this.reset(c)
  }

  reset(c) {
    this.sx = c.sx
    this.sy = c.sy
    this.sz = c.sz
    this.ox = c.ox
    this.oz = c.oz
    this.solid = c.solid || null
    this.shapes = c.shapes || null
    this.flags = c.flags || null
    this.openPassages = c.openPassages || null
    if (!this.data || this.data.length !== c.sx * c.sy * c.sz) this.data = new Uint16Array(c.sx * c.sy * c.sz)
    else this.data.fill(0)
    this.dirty = new Set()
  }

  inBounds(x, y, z) {
    const ix = x + this.ox
    const iz = z + this.oz
    return ix >= 0 && ix < this.sx && y >= 0 && y < this.sy && iz >= 0 && iz < this.sz
  }

  get(x, y, z) {
    if (!this.inBounds(x, y, z)) return 0
    return this.data[(y * this.sz + (z + this.oz)) * this.sx + (x + this.ox)]
  }

  set(x, y, z, id) {
    if (!this.inBounds(x, y, z)) return false
    const i = (y * this.sz + (z + this.oz)) * this.sx + (x + this.ox)
    const old = this.data[i]
    if (old === id) return true
    this.data[i] = id
    this.mark(x, y, z)
    if (this.onSet) this.onSet(x, y, z, old, id)
    return true
  }

  isSolid(x, y, z) {
    const id = this.get(x, y, z)
    return id !== 0 && (!this.solid || this.solid[id] === 1)
  }

  flagsAt(x, y, z) {
    return this.flags ? this.flags[this.get(x, y, z)] : 0
  }

  fluidFlags(pos) {
    if (!this.flags) return 0
    let flags = 0
    const feet = Math.floor(pos.y + 0.1)
    const body = Math.floor(pos.y + 0.9)
    for (let x = Math.floor(pos.x - 0.299); x <= Math.floor(pos.x + 0.299); x++) {
      for (let z = Math.floor(pos.z - 0.299); z <= Math.floor(pos.z + 0.299); z++) {
        flags |= this.flagsAt(x, feet, z) | this.flagsAt(x, body, z)
      }
    }
    return flags
  }

  collectBoxes(x0, x1, y0, y1, z0, z1, feetY, descending) {
    const out = []
    if (this.shapes) y0--
    for (let x = x0; x <= x1; x++) {
      for (let y = y0; y <= y1; y++) {
        for (let z = z0; z <= z1; z++) {
          const id = this.get(x, y, z)
          if (!id || this.openPassages?.get(`${x},${y},${z}`) === id) continue
          if (!this.shapes) {
            if (this.isSolid(x, y, z)) out.push([x, y, z, x + 1, y + 1, z + 1])
            continue
          }
          const flags = this.flags?.[id] ?? 0
          if (flags & SCAFFOLDING) {
            if (!descending && feetY > y + 1 - 1e-5) {
              out.push([x, y + 0.875, z, x + 1, y + 1, z + 1])
            } else if ((flags & SCAFFOLDING_BOTTOM) && feetY > y - 1e-5) {
              out.push([x, y, z, x + 1, y + 0.125, z + 1])
            }
            continue
          }
          const s = this.shapes[id]
          if (!s) continue
          if (s.length === 6) out.push([x + s[0], y + s[1], z + s[2], x + s[3], y + s[4], z + s[5]])
          else for (let k = 0; k < s.length; k += 6) out.push([x + s[k], y + s[k + 1], z + s[k + 2], x + s[k + 3], y + s[k + 4], z + s[k + 5]])
        }
      }
    }
    return out
  }

  markAll() {
    const { sx, sy, sz, data } = this
    const nx = Math.ceil(sx / 16), ny = Math.ceil(sy / 16), nz = Math.ceil(sz / 16)
    const used = new Uint8Array(nx * ny * nz)
    let i = 0
    for (let y = 0; y < sy; y++) {
      for (let z = 0; z < sz; z++) {
        for (let x = 0; x < sx; x++, i++) {
          if (data[i]) used[((y >> 4) * nz + (z >> 4)) * nx + (x >> 4)] = 1
        }
      }
    }
    for (let cx = 0; cx < nx; cx++) {
      for (let cy = 0; cy < ny; cy++) {
        for (let cz = 0; cz < nz; cz++) {
          if (used[(cy * nz + cz) * nx + cx]) this.dirty.add(`${cx},${cy},${cz}`)
        }
      }
    }
  }

  mark(x, y, z) {
    const ix = x + this.ox
    const iz = z + this.oz
    const cx1 = Math.min((ix + 1) >> 4, (this.sx - 1) >> 4)
    const cy1 = Math.min((y + 1) >> 4, (this.sy - 1) >> 4)
    const cz1 = Math.min((iz + 1) >> 4, (this.sz - 1) >> 4)
    for (let cx = Math.max((ix - 1) >> 4, 0); cx <= cx1; cx++) {
      for (let cy = Math.max((y - 1) >> 4, 0); cy <= cy1; cy++) {
        for (let cz = Math.max((iz - 1) >> 4, 0); cz <= cz1; cz++) this.dirty.add(`${cx},${cy},${cz}`)
      }
    }
  }
}
