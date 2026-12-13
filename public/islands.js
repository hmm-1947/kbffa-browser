const load = src => new Promise(resolve => {
  const img = new Image()
  img.onload = () => resolve(img)
  img.onerror = () => resolve(null)
  img.src = src
})

const MATERIALS = {
  grass: ['grass_top', 'grass_side', 'dirt'],
  stone: ['stone', 'stone', 'stone'],
  sandstone: ['sandstone_top', 'sandstone', 'sandstone'],
  oak: ['oak_planks', 'oak_planks', 'oak_planks']
}

function tinted(img) {
  if (!img) return null
  const c = document.createElement('canvas')
  c.width = c.height = 16
  const g = c.getContext('2d')
  g.drawImage(img, 0, 0, 16, 16, 0, 0, 16, 16)
  const data = g.getImageData(0, 0, 16, 16)
  const d = data.data
  for (let i = 0; i < d.length; i += 4) {
    if (Math.abs(d[i] - d[i + 1]) < 8 && Math.abs(d[i + 1] - d[i + 2]) < 8) {
      d[i] *= .55
      d[i + 1] *= .82
      d[i + 2] *= .35
    }
  }
  g.putImageData(data, 0, 0)
  return c
}

async function island(canvas) {
  const [w, h] = canvas.dataset.island.split(',').map(Number)
  const names = MATERIALS[canvas.dataset.block]
  const [top, side, under] = await Promise.all(names.map(n => load(`/textures/blocks/${n}.png`)))
  const faces = { top: canvas.dataset.block === 'grass' ? tinted(top) : top, side, under }
  const s = 48
  const layers = Math.max(1, Math.min(w, h, 3))
  canvas.width = (w + h) * s
  canvas.height = (w + h) * s / 2 + layers * s
  const g = canvas.getContext('2d')
  const face = (img, m, shade) => {
    if (!img) return
    g.setTransform(...m)
    g.imageSmoothingEnabled = false
    g.drawImage(img, 0, 0, 16, 16, 0, 0, 1.02, 1.02)
    g.fillStyle = `rgba(0,0,0,${shade})`
    g.fillRect(0, 0, 1.02, 1.02)
  }
  for (let z = layers - 1; z >= 0; z--) {
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        if (x < z / 2 || y < z / 2 || x >= w - z / 2 || y >= h - z / 2) continue
        const px = (h + x - y) * s
        const py = (x + y) * s / 2 + z * s
        const wall = z ? faces.under : faces.side
        face(faces.top, [s, s / 2, -s, s / 2, px, py], 0)
        face(wall, [s, s / 2, 0, s, px - s, py + s / 2], .2)
        face(wall, [s, -s / 2, 0, s, px, py + s], .42)
      }
    }
  }
}

async function players() {
  const skin = await load('/textures/entity/steve.png')
  if (!skin) return
  for (const canvas of document.querySelectorAll('[data-player]')) {
    canvas.width = 16
    canvas.height = 32
    const g = canvas.getContext('2d')
    for (const [sx, sy, w, h, x, y] of [[8, 8, 8, 8, 4, 0], [20, 20, 8, 12, 4, 8], [44, 20, 4, 12, 0, 8], [44, 20, 4, 12, 12, 8], [4, 20, 4, 12, 4, 20], [4, 20, 4, 12, 8, 20]]) {
      g.drawImage(skin, sx, sy, w, h, x, y, w, h)
    }
  }
}

document.querySelectorAll('[data-island]').forEach(island)
players()
