const load = src => new Promise(resolve => {
  const image = new Image()
  image.onload = () => resolve(image)
  image.onerror = () => resolve(null)
  image.src = src
})

const tinted = (image) => {
  const c = document.createElement('canvas')
  c.width = c.height = 16
  const g = c.getContext('2d')
  g.drawImage(image, 0, 0, 16, 16, 0, 0, 16, 16)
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

const PARTS = [[8, 8, 8, 8, 4, 0], [20, 20, 8, 12, 4, 8], [44, 20, 4, 12, 0, 8], [44, 20, 4, 12, 12, 8], [4, 20, 4, 12, 4, 20], [4, 20, 4, 12, 8, 20]]

export async function drawMenuPerch(canvas) {
  const [top, side, steve] = await Promise.all(['/textures/blocks/grass_top.png', '/textures/blocks/grass_side.png', '/textures/entity/steve.png'].map(load))
  if (!top || !side) return
  const s = 16
  const oy = 24
  canvas.width = 32
  canvas.height = 56
  const g = canvas.getContext('2d')
  g.imageSmoothingEnabled = false
  const face = (image, m, shade) => {
    g.setTransform(...m)
    g.drawImage(image, 0, 0, 16, 16, 0, 0, 1.02, 1.02)
    g.fillStyle = `rgba(0,0,0,${shade})`
    g.fillRect(0, 0, 1.02, 1.02)
  }
  face(tinted(top), [s, s / 2, -s, s / 2, s, oy], 0)
  face(side, [s, s / 2, 0, s, 0, oy + s / 2], .2)
  face(side, [s, -s / 2, 0, s, s, oy + s], .42)
  g.setTransform(1, 0, 0, 1, 0, 0)
  if (!steve) return
  for (const [sx, sy, w, h, x, y] of PARTS) g.drawImage(steve, sx, sy, w, h, x + 8, y, w, h)
}
